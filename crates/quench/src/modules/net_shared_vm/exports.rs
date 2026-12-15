//! The native `net` module object and the IP address predicates.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::super::net_class_shared_vm::Operations;
use super::*;

pub(crate) fn module(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let module = context.object_rooted()?; // AUDIT(TOD-2544 #63c) open work order (do it, then delete this comment; never delete it unfixed): make module() a table walk over the catalog rows in host/shared_vm/catalog/net.rs; rows carry the bound data
    let operations = net_operations(context)?;
    let surface = crate::modules::net_class_shared_vm::build(context, &operations)?;
    export_surface(context, module, &surface)?;
    export_predicates(context, module)?;
    let options_data = node_state(context)
        .borrow()
        .net
        .socket_option_keys
        .ok_or_else(|| RootedError::host("socket option metadata missing"))?;
    let key = context.string_rooted("module");
    install_members(
        context,
        options_data,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::of(&[]),
        &[module],
    )?;
    let retained = context.retain(surface_value(&surface, "Socket"))?;
    node_state(context).borrow_mut().net.socket_constructor = Some(retained);
    Ok(module)
}

/// The host function registered as `$name`, as a value of the net operation table.
macro_rules! host_fn {
    ($context:expr, $name:literal) => {
        $context.host_function(crate::host::shared_vm::operation!($name))?
    };
}

/// A host constructor registered as `$name`, as a value of the net operation table.
macro_rules! host_ctor {
    ($context:expr, $name:literal) => {
        $context.host_constructor_named(crate::host::shared_vm::operation!($name), "")?
    };
}

/// A host function registered as `$name` over `$data`, as a value of the net operation table.
macro_rules! host_fn_with_data {
    ($context:expr, $name:literal, $data:expr) => {
        $context.host_function_with_data(crate::host::shared_vm::operation!($name), $data)?
    };
}

/// The values several net operations share: the close and stream hooks and the internal
/// net options.
struct SharedHooks {
    destroy: RootId,
    duplex: RootId,
    byte_length: RootId,
    emitter: RootId,
    normalized_args: RootId,
    init_socket_options: RootId,
    set_no_delay: RootId,
    set_keep_alive: RootId,
    init_server_options: RootId,
}

/// The guest-facing operations of the net class, each a host function over its shared state.
fn net_operations(context: &mut NativeContext<'_>) -> Result<Operations, RootedError> {
    let shared = shared_hooks(context)?;
    Ok(Operations {
        connect: host_fn!(context, "netConnect"),
        write: host_fn!(context, "netSocketWrite"),
        end: host_fn!(context, "netSocketEnd"),
        destroy: shared.destroy,
        encoding: host_fn!(context, "netSocketSetEncoding"),
        listen: host_ctor!(context, "netServerListen"),
        close: host_ctor!(context, "netServerClose"),
        address: host_ctor!(context, "netServerAddress"),
        account: host_fn_with_data!(context, "netSocketAccountWrite", shared.byte_length),
        endpoint: host_fn!(context, "netNormalizeEndpoint"),
        server_reference: host_fn!(context, "netServerReference"),
        socket_reference: host_fn!(context, "netSocketReference"),
        unref_timeout: host_fn!(context, "netSocketUnrefTimeout"),
        socket_options: host_fn!(context, "netSocketOptions"),
        server_options: host_fn!(context, "netServerOptions"),
        init_end: host_fn!(context, "netSocketInitEnd"),
        readable_end: readable_end_hook(context, shared.duplex)?,
        init_server_emitter: host_fn_with_data!(context, "netServerInitEmitter", shared.emitter),
        init_socket_options: shared.init_socket_options,
        set_no_delay: shared.set_no_delay,
        set_keep_alive: shared.set_keep_alive,
        init_server_options: shared.init_server_options,
        get_connections: host_fn!(context, "netServerGetConnections"),
        initialize_read: host_fn!(context, "netSocketInitializeRead"),
        read: read_hook(context)?,
        end_stream: end_stream_hook(context, shared.duplex, shared.byte_length)?,
        duplex: shared.duplex,
        emitter: shared.emitter,
        normalized_args: shared.normalized_args,
        async_id: async_id_symbol(context)?,
    })
}

/// The close, stream and internal net values that the operation table is built from.
fn shared_hooks(context: &mut NativeContext<'_>) -> Result<SharedHooks, RootedError> {
    let destroy = close_destroy(context)?;
    let (duplex, byte_length) = stream_base(context)?;
    let emitter = emitter_constructor(context)?;
    let internal_net = crate::modules::net_internal_shared_vm::module(context)?;
    let [
        init_socket_options,
        set_no_delay,
        set_keep_alive,
        init_server_options,
    ] = crate::modules::net_socket_options::install(context, internal_net)?;
    let normalized_args =
        context.get_named_property_rooted(internal_net, "normalizedArgsSymbol")?;
    Ok(SharedHooks {
        destroy,
        duplex,
        byte_length,
        emitter,
        normalized_args,
        init_socket_options,
        set_no_delay,
        set_keep_alive,
        init_server_options,
    })
}

/// Destruction latches its outcome before guest error handlers run, and the close-completed
/// callback is retained for the transport.
fn close_destroy(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let close_outcome = context.symbol_rooted(Some("kSocketCloseHadError"));
    let destroy = context.host_function_with_data(
        crate::host::shared_vm::operation!("netSocketDestroy"),
        close_outcome,
    )?;
    let close_completed = context.host_function_with_data(
        crate::host::shared_vm::operation!("netSocketCloseCompleted"),
        close_outcome,
    )?;
    let close_completed = context.retain(close_completed)?;
    node_state(context).borrow_mut().net.socket_close_completed = Some(close_completed);
    Ok(destroy)
}

/// The Duplex class and `Buffer.byteLength`, from which the stream operations are built.
fn stream_base(context: &mut NativeContext<'_>) -> Result<(RootId, RootId), RootedError> {
    let stream = crate::host::shared_vm::commonjs::stream_module(context)?;
    let duplex = context.get_named_property_rooted(stream, "Duplex")?;
    let global = context.global_root()?;
    let buffer = context.get_named_property_rooted(global, "Buffer")?;
    let byte_length = context.get_named_property_rooted(buffer, "byteLength")?;
    Ok((duplex, byte_length))
}

fn readable_end_hook(
    context: &mut NativeContext<'_>,
    duplex: RootId,
) -> Result<RootId, RootedError> {
    let fin = context.host_function_with_data(
        crate::host::shared_vm::operation!("netSocketWriteAfterFin"),
        duplex,
    )?;
    let fin = crate::modules::net_internal_shared_vm::method(context, fin, "writeAfterFIN")?;
    let readable_end = context.host_function_with_data(
        crate::host::shared_vm::operation!("netSocketReadableEnd"),
        fin,
    )?;
    crate::modules::net_internal_shared_vm::method(context, readable_end, "onReadableStreamEnd")
}

fn end_stream_hook(
    context: &mut NativeContext<'_>,
    duplex: RootId,
    byte_length: RootId,
) -> Result<RootId, RootedError> {
    let duplex_prototype = context.get_named_property_rooted(duplex, "prototype")?;
    let original_end = context.get_named_property_rooted(duplex_prototype, "end")?;
    let end_data = context.array_rooted(&[original_end, byte_length])?;
    context.host_function_with_data(
        crate::host::shared_vm::operation!("netSocketEndStream"),
        end_data,
    )
}

fn read_hook(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let read = context.host_function(crate::host::shared_vm::operation!("netSocketRead"))?;
    crate::modules::net_internal_shared_vm::method(context, read, "_read")
}

fn emitter_constructor(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let emitter_api = node_state(context)
        .borrow()
        .apis
        .event_targets_api
        .ok_or_else(|| RootedError::host("EventEmitter configuration missing"))?;
    context.get_named_property_rooted(emitter_api, "emitterCtor")
}

fn async_id_symbol(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let symbols = crate::modules::util_shared_vm::symbols_binding(context)?;
    context.get_named_property_rooted(symbols, "async_id_symbol")
}

fn export(
    context: &mut NativeContext<'_>,
    module: RootId,
    name: &str,
    value: RootId,
) -> Result<(), RootedError> {
    context
        .assign_named_property_rooted(module, name, value)
        .map(drop)
}

fn surface_value(surface: &[(&'static str, RootId)], name: &str) -> RootId {
    surface
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, value)| *value)
        .expect("built net export")
}

fn export_surface(
    context: &mut NativeContext<'_>,
    module: RootId,
    surface: &[(&'static str, RootId)],
) -> Result<(), RootedError> {
    let simultaneous_accepts = context.host_function_named(
        crate::host::shared_vm::operation!("streamNop"),
        "_setSimultaneousAccepts",
    )?;
    let (block_list, socket_address) = crate::modules::net_block_list::classes(context)?;
    export(
        context,
        module,
        "_normalizeArgs",
        surface_value(surface, "_normalizeArgs"),
    )?;
    export(
        context,
        module,
        "_setSimultaneousAccepts",
        simultaneous_accepts,
    )?;
    export(context, module, "BlockList", block_list)?;
    export(context, module, "SocketAddress", socket_address)?;
    for name in ["connect", "createConnection", "createServer"] {
        export(context, module, name, surface_value(surface, name))?;
    }
    for name in ["Server", "Socket", "Stream"] {
        export(context, module, name, surface_value(surface, name))?;
    }
    Ok(())
}

fn export_predicates(context: &mut NativeContext<'_>, module: RootId) -> Result<(), RootedError> {
    for (name, operation) in [
        ("isIP", marked_operation!("netIsIP")),
        ("isIPv4", marked_operation!("netIsIPv4")),
        ("isIPv6", marked_operation!("netIsIPv6")),
    ] {
        let function = context.host_function_named(operation.id(), name)?;
        export(context, module, name, function)?;
    }
    for (name, operation) in [
        (
            "getDefaultAutoSelectFamily",
            marked_operation!("netGetAutoSelectFamily"),
        ),
        (
            "setDefaultAutoSelectFamily",
            marked_operation!("netSetAutoSelectFamily"),
        ),
        (
            "getDefaultAutoSelectFamilyAttemptTimeout",
            marked_operation!("netGetAutoSelectFamilyAttemptTimeout"),
        ),
        (
            "setDefaultAutoSelectFamilyAttemptTimeout",
            marked_operation!("netSetAutoSelectFamilyAttemptTimeout"),
        ),
    ] {
        let function = context.host_function_named(operation.id(), name)?;
        export(context, module, name, function)?;
    }
    Ok(())
}

pub(crate) fn is_ip(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let ipv4 = is_ipv4(context, receiver, args)?;
    if context.truthy_rooted(ipv4)? {
        return Ok(context.number(f64::from(crate::modules::net_config::IPV4_FAMILY)));
    }
    let ipv6 = is_ipv6(context, receiver, args)?;
    let family = if context.truthy_rooted(ipv6)? {
        crate::modules::net_config::IPV6_FAMILY
    } else {
        crate::modules::net_config::ANY_FAMILY
    };
    Ok(context.number(f64::from(family)))
}

pub(crate) fn is_ipv4(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let input = args.first().copied().unwrap_or_else(|| context.undefined());
    let input = context.to_string(input)?;
    Ok(context.boolean(input.parse::<Ipv4Addr>().is_ok()))
}

pub(crate) fn is_ipv6(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let input = args.first().copied().unwrap_or_else(|| context.undefined());
    let input = context.to_string(input)?;
    let ipv6 = parse_ip(&input).is_some_and(|ip| ip.is_ipv6());
    Ok(context.boolean(ipv6))
}

pub(crate) fn parse_ip(input: &str) -> Option<IpAddr> {
    if let Ok(address) = input.parse::<IpAddr>() {
        return Some(address);
    }
    let (address, zone) = input.rsplit_once('%')?;
    if zone.is_empty()
        || !zone
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b':' | b'-'))
    {
        return None;
    }
    address.parse::<Ipv6Addr>().ok().map(IpAddr::V6)
}
