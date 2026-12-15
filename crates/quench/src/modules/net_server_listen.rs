//! net.Server listen generations and DNS callbacks share the public Node lifecycle.
use super::net_shared_vm;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::js::Context;
use crate::modules::js::{get, node_state};
use quench_runtime::{RootId, RootedError};

#[path = "net_server_listen/bind.rs"]
mod bind;
#[path = "net_server_listen/close.rs"]
mod close;
#[path = "net_server_listen/lookup.rs"]
mod lookup;
#[path = "net_server_listen/permission.rs"]
mod permission;

pub(crate) use close::{close, close_callback, close_pending};
pub(crate) use lookup::lookup_completed;
use permission::check_net_permission;

fn once(
    context: &mut Context<'_>,
    server: RootId,
    event: &str,
    callback: RootId,
) -> Result<(), RootedError> {
    let method = get(context, server, "once")?;
    let event = context.string_rooted(event);
    context.call_rooted(method, server, &[event, callback])?;
    Ok(())
}
fn emit(
    context: &mut Context<'_>,
    server: RootId,
    event: &str,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let method = get(context, server, "emit")?;
    let event = context.string_rooted(event);
    let mut values = vec![event];
    values.extend_from_slice(args);
    context.call_rooted(method, server, &values)
}

fn publish_listen_event(
    context: &mut Context<'_>,
    event: &str,
    server: RootId,
    options: Option<RootId>,
    error: Option<RootId>,
) -> Result<(), RootedError> {
    let message = context.object_rooted()?;
    for (name, value) in [
        ("server", Some(server)),
        ("options", options),
        ("error", error),
    ] {
        if let Some(value) = value {
            let key = context.string_rooted(name);
            install_members(
                context,
                message,
                &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
                Attrs::ENUMERABLE,
                &[value],
            )?;
        }
    }
    crate::modules::diagnostics_channel_shared_vm::publish_named(
        context,
        &format!("tracing:net.server.listen:{event}"),
        message,
    )
}

fn publish_listen_events(
    context: &mut Context<'_>,
    events: &[&str],
    server: RootId,
    options: Option<RootId>,
) -> Result<(), RootedError> {
    for &event in events {
        publish_listen_event(context, event, server, options, None)?;
    }
    Ok(())
}

fn advance(context: &mut Context<'_>, server: RootId) -> Result<RootId, RootedError> {
    let previous = get(context, server, "_listeningId")?;
    let generation = context.numeric_update_rooted(previous, false)?;
    context.assign_named_property_rooted(server, "_listeningId", generation)?;
    Ok(generation)
}

fn original_number(context: &mut Context<'_>, value: RootId) -> Result<RootId, RootedError> {
    let number = context.with_startup_intrinsics(|context| {
        let global = context.global_root()?;
        get(context, global, "Number")
    })?;
    let undefined = context.undefined();
    context.call_rooted(number, undefined, &[value])
}
/// Argument positions that may carry a positional listen backlog.
const POSITIONAL_BACKLOG_ARGS: [usize; 2] = [1, 2];

fn positional_backlog(context: &mut Context<'_>, args: &[RootId]) -> Result<RootId, RootedError> {
    for index in POSITIONAL_BACKLOG_ARGS {
        let value = args
            .get(index)
            .copied()
            .unwrap_or_else(|| context.boolean(false));
        let number = original_number(context, value)?;
        if context
            .rooted_value(number)
            .and_then(|value| value.as_number())
            .is_some_and(|number| number > 0.0)
        {
            return Ok(number);
        }
    }
    Ok(context.undefined())
}

pub(crate) fn install(context: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    let getter = context.host_constructor_named(
        crate::host::shared_vm::operation!("netServerListening"),
        "get",
    )?;
    let descriptor = context.null_object_rooted()?;
    let key = context.string_rooted("get");
    install_members(
        context,
        descriptor,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[getter],
    )?;
    for name in ["enumerable", "configurable"] {
        let key = context.string_rooted(name);
        let yes = context.boolean(true);
        install_members(
            context,
            descriptor,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[yes],
        )?;
    }
    let key = context.string_rooted("listening");
    context.define_property_descriptor_rooted(prototype, key, descriptor)?;
    Ok(())
}

pub(crate) fn listening(
    context: &mut Context<'_>,
    server: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let handle = get(context, server, "_handle")?;
    let active = context.truthy_rooted(handle)?;
    Ok(context.boolean(active))
}

fn listen_resource(
    context: &mut Context<'_>,
    args: &[RootId],
) -> Result<Option<String>, RootedError> {
    let first = args.first().copied().unwrap_or_else(|| context.undefined());
    if let Some(path) = context.string_text(first)? {
        return Ok(Some(path));
    }
    if context.is_object_rooted(first)? {
        let path = get(context, first, "path")?;
        return context.string_text(path);
    }
    Ok(None)
}

/// The `(handle-or-port, host, callback)` operands of `listen`; absent ones are undefined.
fn listen_operands(
    context: &mut Context<'_>,
    args: &[RootId],
) -> Result<(RootId, RootId, RootId), RootedError> {
    let undefined = context.undefined();
    let first = args.first().copied().unwrap_or(undefined);
    let first = if context.is_callable_rooted(first)? {
        context.number(0.0)
    } else {
        first
    };
    let second = args.get(1).copied().unwrap_or(undefined);
    let host = if context.string_text(second)?.is_some() {
        second
    } else {
        undefined
    };
    let callback = args
        .last()
        .copied()
        .filter(|root| context.is_callable_rooted(*root).unwrap_or(false))
        .unwrap_or(undefined);
    Ok((first, host, callback))
}

pub(crate) fn listen(
    context: &mut Context<'_>,
    server: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let handle = get(context, server, "_handle")?;
    if context.truthy_rooted(handle)? {
        return reject_already_listening(context);
    }
    let resource = listen_resource(context, args)?;
    check_net_permission(context, resource.as_deref())?;
    let (first, host, callback) = listen_operands(context, args)?;
    if let Some(result) = listen_transferred_handle(context, server, args, first, callback)? {
        return Ok(result);
    }
    listen_normalized(context, server, args, host, callback, first)
}

fn reject_already_listening(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    let error =
        context.error_rooted("Listen method has been called more than once without closing.")?;
    super::node_errors_shared_vm::decorate_error(
        context,
        error,
        crate::modules::codes::SERVER_ALREADY_LISTEN,
    )?;
    Err(context.throw(error))
}

/// Starts a listen: the `start` and `asyncStart` events, then the one-shot `listening` callback.
fn begin_listen(
    context: &mut Context<'_>,
    server: RootId,
    callback: RootId,
    options: Option<RootId>,
) -> Result<(), RootedError> {
    publish_listen_events(context, &["start", "asyncStart"], server, options)?;
    if context.is_callable_rooted(callback)? {
        once(context, server, "listening", callback)?;
    }
    Ok(())
}

/// Accepts an already-open TCP listener in `server.listen(handle)`. Child-process IPC rebuilds
/// the public handle identity before this call, so the handle attaches to the new Server
/// instead of going through the address/options normalizer (which requires port or path).
fn listen_transferred_handle(
    context: &mut Context<'_>,
    server: RootId,
    args: &[RootId],
    first: RootId,
    callback: RootId,
) -> Result<Option<RootId>, RootedError> {
    let Some(listener) = super::net_reference_shared_vm::optional_handle_id(context, first)? else {
        return Ok(None);
    };
    let is_tcp_listener =
        net_shared_vm::listener_is_tcp(&node_state(context).borrow().tcp, listener);
    let is_tcp_handle =
        net_shared_vm::native_tcp_is_open(&node_state(context).borrow().tcp, listener);
    if !is_tcp_listener && !is_tcp_handle {
        return Ok(None);
    }
    if !is_tcp_listener {
        adopt_tcp_handle(context, args, listener)?;
    }
    attach_listener(context, server, listener, callback).map(Some)
}

/// Binds a transferred TCP handle that is not yet listening, on the backlog the arguments give.
fn adopt_tcp_handle(
    context: &mut Context<'_>,
    args: &[RootId],
    listener: u64,
) -> Result<(), RootedError> {
    let fallback = positional_backlog(context, args)?;
    let backlog = if context.truthy_rooted(fallback)? {
        net_shared_vm::convert_listen_backlog(context, fallback)?
    } else {
        net_shared_vm::DEFAULT_TCP_LISTEN_BACKLOG
    };
    let result = {
        let shared = node_state(context);
        let mut shared = shared.borrow_mut();
        net_shared_vm::native_tcp_listen(&mut shared.tcp, listener, backlog)
    };
    if let Err(error) = result {
        return Err(RootedError::host(format!(
            "cannot listen on transferred TCP handle: {error}"
        )));
    }
    Ok(())
}

fn attach_listener(
    context: &mut Context<'_>,
    server: RootId,
    listener: u64,
    callback: RootId,
) -> Result<RootId, RootedError> {
    begin_listen(context, server, callback, None)?;
    advance(context, server)?;
    let result = net_shared_vm::register_server(context, server, listener)?;
    publish_listen_events(context, &["asyncEnd", "end"], server, None)?;
    Ok(result)
}

fn listen_normalized(
    context: &mut Context<'_>,
    server: RootId,
    args: &[RootId],
    host: RootId,
    callback: RootId,
    first: RootId,
) -> Result<RootId, RootedError> {
    let no = context.boolean(false);
    let undefined = context.undefined();
    let plan =
        super::net_endpoint_shared_vm::normalize(context, undefined, &[first, host, callback, no])?;
    let options = get(context, plan, "options")?;
    begin_listen(context, server, callback, Some(options))?;
    let fallback = positional_backlog(context, args)?;
    let settings = listen_settings(context, plan, fallback)?;
    let generation = advance(context, server)?;
    listen_plan(context, server, plan, &settings, generation)
}

/// The listen options a normalized endpoint plan carries.
struct ListenSettings {
    options: RootId,
    reuse_port: bool,
    backlog: RootId,
}

fn listen_settings(
    context: &mut Context<'_>,
    plan: RootId,
    fallback: RootId,
) -> Result<ListenSettings, RootedError> {
    let options = get(context, plan, "options")?;
    let reuse_port = reuse_port_option(context, options)?;
    let backlog = backlog_option(context, options, fallback)?;
    Ok(ListenSettings {
        options,
        reuse_port,
        backlog,
    })
}

fn reuse_port_option(context: &mut Context<'_>, options: RootId) -> Result<bool, RootedError> {
    if !context.is_object_rooted(options)? {
        return Ok(false);
    }
    let requested = get(context, options, "reusePort")?;
    context.truthy_rooted(requested)
}

/// The option backlog, else the positional fallback, else Node's default backlog.
fn backlog_option(
    context: &mut Context<'_>,
    options: RootId,
    fallback: RootId,
) -> Result<RootId, RootedError> {
    let mut backlog = if context.is_object_rooted(options)? {
        get(context, options, "backlog")?
    } else {
        context.undefined()
    };
    if !context.truthy_rooted(backlog)? {
        backlog = fallback;
    }
    if !context.truthy_rooted(backlog)? {
        backlog = context.number(f64::from(net_shared_vm::DEFAULT_TCP_LISTEN_BACKLOG));
    }
    Ok(backlog)
}

fn listen_plan(
    context: &mut Context<'_>,
    server: RootId,
    plan: RootId,
    settings: &ListenSettings,
    generation: RootId,
) -> Result<RootId, RootedError> {
    let address = get(context, plan, "address")?;
    if let Some(result) = listen_path(context, server, address)? {
        return Ok(result);
    }
    let port = endpoint_port(context, address);
    let host = get(context, plan, "host")?;
    listen_resolved_host(context, server, host, port, settings, generation)
}

/// A Unix socket path listens locally; other platforms reject a string address.
#[cfg(unix)]
fn listen_path(
    context: &mut Context<'_>,
    server: RootId,
    address: RootId,
) -> Result<Option<RootId>, RootedError> {
    match context.string_text(address)? {
        Some(path) => net_shared_vm::listen_local_server(context, server, &path).map(Some),
        None => Ok(None),
    }
}

#[cfg(not(unix))]
fn listen_path(
    context: &mut Context<'_>,
    _server: RootId,
    address: RootId,
) -> Result<Option<RootId>, RootedError> {
    if context.string_text(address)?.is_some() {
        return Err(RootedError::host("invalid TCP port"));
    }
    Ok(None)
}

fn endpoint_port(context: &mut Context<'_>, address: RootId) -> u16 {
    context
        .rooted_value(address)
        .and_then(|value| value.as_number())
        .unwrap_or(0.0) as u16
}

/// Node's `listenInCluster` runs before a named host is resolved or the wildcard is bound.
fn listen_resolved_host(
    context: &mut Context<'_>,
    server: RootId,
    host: RootId,
    port: u16,
    settings: &ListenSettings,
    generation: RootId,
) -> Result<RootId, RootedError> {
    if !is_exclusive(context, settings.options)? && crate::modules::cluster::worker_active(context)
    {
        let host = context.string_text(host)?;
        return crate::modules::cluster::child::listen(
            context,
            server,
            host,
            f64::from(port),
            settings.backlog,
        );
    }
    if context.truthy_rooted(host)? {
        lookup::start_host_lookup(context, server, host, port, settings, generation)?;
        return Ok(server);
    }
    bind::listen_wildcard_endpoint(context, server, settings, port)
}

/// Node's `exclusive` option: a worker's exclusive server does not listen through the primary.
fn is_exclusive(context: &mut Context<'_>, options: RootId) -> Result<bool, RootedError> {
    if !context.is_object_rooted(options)? {
        return Ok(false);
    }
    let exclusive = get(context, options, "exclusive")?;
    context.truthy_rooted(exclusive)
}
