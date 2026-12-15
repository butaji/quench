//! `new ClientRequest(input, options, cb)`: the agent a request is routed through, the protocol
//! and path it is routed by, and the sequence that renders its head and opens its connection.

use super::connect::{connection_host, connection_options, open_connection};
use super::head::{Endpoint, keep_alive_flags, render_headers, request_flags};
use super::options::{header_options, request_method, request_options, timeout_and_signal};
use super::*;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_coded};

/// The bytes a request path may hold (`INVALID_PATH_REGEX` rejects the rest).
const PATH_BYTES: std::ops::RangeInclusive<u16> = 0x21..=0xff;

/// The protocol and path a request is routed by, and the port it defaults to.
#[derive(Clone, Copy)]
struct Route {
    protocol: RootId,
    path: RootId,
    default_port: RootId,
}

/// `new ClientRequest(input, options, cb)`.
pub(crate) fn construct(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<(), RootedError> {
    let undefined = c.undefined();
    outgoing::initialize(c, this, undefined)?;
    let (options, callback) = request_options(c, args)?;
    let (agent, default_agent, create_connection) = select_agent(c, options)?;
    put(c, this, "agent", agent)?;
    let has_agent = c.truthy_rooted(agent)?;
    let route = resolve_route(c, options, agent, default_agent, has_agent)?;
    let (connect_options, port) = connection_options(c, options, route.default_port)?;
    let (host, set_host) = connection_host(c, options, connect_options)?;
    let socket_path = get(c, options, "socketPath")?;
    put(c, this, "socketPath", socket_path)?;
    timeout_and_signal(c, this, options, connect_options)?;
    let method_text = request_method(c, this, options)?;
    header_options(c, this, options)?;
    let path = request_path(c, this, route, callback)?;
    request_flags(c, this, &method_text, route.protocol, host)?;
    if has_agent {
        keep_alive_flags(c, this, agent)?;
    }
    let endpoint = Endpoint {
        host,
        port,
        default_port: route.default_port,
        set_host,
    };
    render_headers(c, this, options, &method_text, path, endpoint)?;
    if has_agent {
        return call_method(c, agent, "addRequest", &[this, connect_options]).map(drop);
    }
    open_connection(c, this, connect_options, socket_path, create_connection)
}

/// The agent a request goes through, the default agent it falls back to, and the connection
/// factory the options give.
fn select_agent(
    c: &mut Context<'_>,
    options: RootId,
) -> Result<(RootId, RootId, RootId), RootedError> {
    let mut agent = get(c, options, "agent")?;
    let default_agent = get(c, options, "_defaultAgent")?;
    let default_agent = if c.truthy_rooted(default_agent)? {
        default_agent
    } else {
        class(c, Class::GlobalAgent)?
    };
    let create_connection = get(c, options, "createConnection")?;
    if c.rooted_value(agent).and_then(|value| value.as_bool()) == Some(false) {
        let agent_class = get(c, default_agent, "constructor")?;
        agent = c.construct_rooted(agent_class, agent_class, &[])?;
    } else if is_nullish(c, agent) {
        if !c.is_callable_rooted(create_connection)? {
            agent = default_agent;
        }
    } else {
        check_agent_like(c, agent)?;
    }
    Ok((agent, default_agent, create_connection))
}

/// An agent must offer `addRequest`.
fn check_agent_like(c: &mut Context<'_>, agent: RootId) -> Result<(), RootedError> {
    let add_request = get(c, agent, "addRequest")?;
    if c.is_callable_rooted(add_request)? {
        return Ok(());
    }
    Err(
        match crate::modules::util_shared_vm::argument_type_error_with_expected(
            c,
            agent,
            "options.agent",
            "one of Agent-like Object, undefined, or false",
        ) {
            Ok(error) | Err(error) => error,
        },
    )
}

/// The protocol and path a request is routed by, checked against its agent.
fn resolve_route(
    c: &mut Context<'_>,
    options: RootId,
    agent: RootId,
    default_agent: RootId,
    has_agent: bool,
) -> Result<Route, RootedError> {
    let protocol = get(c, options, "protocol")?;
    let default_protocol = get(c, default_agent, "protocol")?;
    let protocol = if c.truthy_rooted(protocol)? {
        protocol
    } else {
        default_protocol
    };
    let agent_protocol = if has_agent {
        get(c, agent, "protocol")?
    } else {
        c.undefined()
    };
    let expected = if c.truthy_rooted(agent_protocol)? {
        agent_protocol
    } else {
        default_protocol
    };
    let path = get(c, options, "path")?;
    check_path(c, path)?;
    check_protocol(c, protocol, expected)?;
    let default_port = default_port_of(c, options, agent, has_agent)?;
    Ok(Route {
        protocol,
        path,
        default_port,
    })
}

/// A request path holds only the bytes `PATH_BYTES` names.
fn check_path(c: &mut Context<'_>, path: RootId) -> Result<(), RootedError> {
    if !c.truthy_rooted(path)? {
        return Ok(());
    }
    let units = c.to_string_code_units(path)?;
    if units.iter().any(|unit| !PATH_BYTES.contains(unit)) {
        return Err(throw_coded(
            c,
            ErrorClass::TypeError,
            crate::modules::codes::UNESCAPED_CHARACTERS,
            "Request path contains unescaped characters",
        ));
    }
    Ok(())
}

/// The request's protocol must be the one its agent speaks.
fn check_protocol(
    c: &mut Context<'_>,
    protocol: RootId,
    expected: RootId,
) -> Result<(), RootedError> {
    if c.strict_equal_rooted(protocol, expected)? {
        return Ok(());
    }
    let message = format(
        c,
        "Protocol \"%s\" not supported. Expected \"%s\"",
        &[protocol, expected],
    )?;
    Err(throw_coded(
        c,
        ErrorClass::TypeError,
        crate::modules::codes::INVALID_PROTOCOL,
        &message,
    ))
}

/// The port a request defaults to: its options', else its agent's.
fn default_port_of(
    c: &mut Context<'_>,
    options: RootId,
    agent: RootId,
    has_agent: bool,
) -> Outcome {
    let default_port = get(c, options, "defaultPort")?;
    if c.truthy_rooted(default_port)? {
        Ok(default_port)
    } else if has_agent {
        get(c, agent, "defaultPort")
    } else {
        Ok(c.undefined())
    }
}

/// The request's `path` (`/` when none is given), and its `response` listener.
fn request_path(c: &mut Context<'_>, this: RootId, route: Route, callback: RootId) -> Outcome {
    let path = if c.truthy_rooted(route.path)? {
        route.path
    } else {
        c.string_rooted("/")
    };
    put(c, this, "path", path)?;
    if c.truthy_rooted(callback)? {
        once(c, this, "response", callback)?;
    }
    Ok(path)
}
