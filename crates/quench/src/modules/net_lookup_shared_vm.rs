//! Net lookup callbacks retain endpoint ownership before requesting OS connect.
use super::net_shared_vm;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};
use crate::modules::js::{get, node_state};
use quench_runtime::{NativeContext, RootId, RootedError};

mod delivery;
pub(crate) use delivery::result;

const IPV4_FAMILY: f64 = super::net_config::IPV4_FAMILY as f64;
const IPV6_FAMILY: f64 = super::net_config::IPV6_FAMILY as f64;

fn is_ip_family(family: Option<f64>) -> bool {
    family.is_some_and(|value| value == IPV4_FAMILY || value == IPV6_FAMILY)
}

/// The value of a lookup option, or `fallback` when the options object is absent.
fn option_value(
    context: &mut NativeContext<'_>,
    options: RootId,
    has_options: bool,
    name: &str,
    fallback: RootId,
) -> Result<RootId, RootedError> {
    if has_options {
        get(context, options, name)
    } else {
        Ok(fallback)
    }
}

/// The `dns.lookup` hints: the option when truthy, else zero; `AI_ADDRCONFIG` for an
/// unspecified family.
fn dns_hints(
    context: &mut NativeContext<'_>,
    options: RootId,
    has_options: bool,
    family_number: Option<f64>,
    undefined: RootId,
) -> Result<RootId, RootedError> {
    let hints = option_value(context, options, has_options, "hints", undefined)?;
    let mut hints = if context.truthy_rooted(hints)? {
        hints
    } else {
        context.number(0.0)
    };
    if !is_ip_family(family_number)
        && context
            .rooted_value(hints)
            .and_then(|value| value.as_number())
            == Some(0.0)
    {
        #[cfg(unix)]
        {
            hints = context.number(f64::from(libc::AI_ADDRCONFIG));
        }
    }
    Ok(hints)
}

/// The `lookup` option, or the default `dns.lookup`.
fn lookup_function(
    context: &mut NativeContext<'_>,
    options: RootId,
    has_options: bool,
    undefined: RootId,
) -> Result<RootId, RootedError> {
    let lookup = option_value(context, options, has_options, "lookup", undefined)?;
    if context.truthy_rooted(lookup)? {
        return Ok(lookup);
    }
    let dns = crate::host::shared_vm::commonjs::dns_module(context)?;
    get(context, dns, "lookup")
}

/// The state object a lookup callback reads back from its host function data.
fn lookup_owner(
    context: &mut NativeContext<'_>,
    socket: RootId,
    host: RootId,
    port: RootId,
    options: RootId,
    id: u64,
    all: bool,
) -> Result<RootId, RootedError> {
    let owner = context.object_rooted()?;
    let id_root = context.number(id as f64);
    let all_root = context.boolean(all);
    for (name, value) in [
        ("id", id_root),
        ("socket", socket),
        ("host", host),
        ("port", port),
        ("options", options),
        ("all", all_root),
    ] {
        let install_key = context.string_rooted(name);
        install_members(
            context,
            owner,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    Ok(owner)
}

fn requested_family(
    context: &mut NativeContext<'_>,
    options: RootId,
    has_options: bool,
    undefined: RootId,
) -> Result<RootId, RootedError> {
    let family = option_value(context, options, has_options, "family", undefined)?;
    Ok(match context.string_text(family)?.as_deref() {
        Some("IPv4") => context.number(IPV4_FAMILY),
        Some("IPv6") => context.number(IPV6_FAMILY),
        _ => family,
    })
}

/// The options object `dns.lookup` receives: family, hints and, for `all`, the flag.
fn build_dns_options(
    context: &mut NativeContext<'_>,
    options: RootId,
    has_options: bool,
    family: RootId,
    family_number: Option<f64>,
    all: bool,
    undefined: RootId,
) -> Result<RootId, RootedError> {
    let dns_options = context.object_rooted()?;
    install_members(
        context,
        dns_options,
        &[Member::Data(Key::Name("family"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[family],
    )?;
    let hints = dns_hints(context, options, has_options, family_number, undefined)?;
    install_members(
        context,
        dns_options,
        &[Member::Data(Key::Name("hints"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[hints],
    )?;
    if all {
        let yes = context.boolean(true);
        install_members(
            context,
            dns_options,
            &[Member::Data(Key::Name("all"), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[yes],
        )?;
    }
    Ok(dns_options)
}

pub(super) fn start(
    context: &mut NativeContext<'_>,
    socket: RootId,
    host: RootId,
    port: RootId,
    options: RootId,
) -> Result<RootId, RootedError> {
    let state = node_state(context);
    let id =
        net_shared_vm::reserve_lookup(&mut state.borrow_mut().tcp).map_err(RootedError::host)?;
    net_shared_vm::register_socket(context, socket, id)?;
    let undefined = context.undefined();
    let has_options = context.is_object_rooted(options)?;
    let family = requested_family(context, options, has_options, undefined)?;
    let family_number = family_of(context, family);
    let local_address = option_value(context, options, has_options, "localAddress", undefined)?;
    let auto = super::net_options_shared_vm::connect_family_options(context, options)?;
    let all = !is_ip_family(family_number) && !context.truthy_rooted(local_address)? && auto;
    let dns_options = build_dns_options(
        context,
        options,
        has_options,
        family,
        family_number,
        all,
        undefined,
    )?;
    let lookup = lookup_function(context, options, has_options, undefined)?;
    let owner = lookup_owner(context, socket, host, port, options, id, all)?;
    let callback = context.host_function_named_with_data(
        crate::host::shared_vm::operation!("netLookupResult"),
        "emitLookup",
        owner,
    )?;
    let name = context.string_rooted("_host");
    context.set_property_rooted(socket, name, host, socket)?;
    context.call_rooted(lookup, undefined, &[host, dns_options, callback])?;
    Ok(socket)
}

/// The numeric family of a lookup callback value, when it is a number.
fn family_of(context: &NativeContext<'_>, family: RootId) -> Option<f64> {
    context
        .rooted_value(family)
        .and_then(|value| value.as_number())
}

fn active(context: &mut NativeContext<'_>, socket: RootId, id: u64) -> Result<bool, RootedError> {
    let state = node_state(context);
    if !net_shared_vm::is_looking_up(&state.borrow().tcp, id) {
        return Ok(false);
    }
    let connecting = get(context, socket, "connecting")?;
    context.truthy_rooted(connecting)
}
fn emit_lookup(
    context: &mut NativeContext<'_>,
    socket: RootId,
    error: RootId,
    ip: RootId,
    family: RootId,
    host: RootId,
) -> Result<(), RootedError> {
    let emit = get(context, socket, "emit")?;
    let event = context.string_rooted("lookup");
    context.call_rooted(emit, socket, &[event, error, ip, family, host])?;
    Ok(())
}
fn fail(
    context: &mut NativeContext<'_>,
    socket: RootId,
    error: RootId,
) -> Result<RootId, RootedError> {
    let callback = context.host_function(crate::host::shared_vm::operation!("netLookupError"))?;
    let undefined = context.undefined();
    super::shared_event_loop::queue_next_tick(context, callback, undefined, &[socket, error])?;
    Ok(undefined)
}
fn detail(context: &mut NativeContext<'_>, value: RootId) -> Result<String, RootedError> {
    if context.is_symbol_rooted(value)? {
        let inspect = super::util_shared_vm::internal_inspect(context)?;
        let undefined = context.undefined();
        let text = context.call_rooted(inspect, undefined, &[value])?;
        context.to_string(text)
    } else {
        context.to_string(value)
    }
}
fn invalid_ip(context: &mut NativeContext<'_>, ip: RootId) -> Result<RootId, RootedError> {
    let ip = if context.is_object_rooted(ip)? && !context.is_callable_rooted(ip)? {
        let inspect = super::util_shared_vm::internal_inspect(context)?;
        let options = context.object_rooted()?;
        let depth = context.number(0.0);
        install_members(
            context,
            options,
            &[Member::Data(Key::Name("depth"), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[depth],
        )?;
        let undefined = context.undefined();
        let text = context.call_rooted(inspect, undefined, &[ip, options])?;
        context.to_string(text)?
    } else {
        detail(context, ip)?
    };
    let error = context.type_error_rooted(&format!("Invalid IP address: {ip}"))?;
    super::node_errors_shared_vm::decorate_type_error(
        context,
        error,
        crate::modules::codes::INVALID_IP_ADDRESS,
    )?;
    Ok(error)
}
fn invalid_family(
    context: &mut NativeContext<'_>,
    owner: RootId,
    family: RootId,
) -> Result<RootId, RootedError> {
    let options = get(context, owner, "options")?;
    let (host, port) = if context.is_object_rooted(options)? {
        (
            get(context, options, "host")?,
            get(context, options, "port")?,
        )
    } else {
        (get(context, owner, "host")?, get(context, owner, "port")?)
    };
    let family_text = detail(context, family)?;
    let host_text = detail(context, host)?;
    let port_text = detail(context, port)?;
    let error = context.range_error_rooted(&format!(
        "Invalid address family: {family_text} {host_text}:{port_text}"
    ))?;
    super::node_errors_shared_vm::decorate_range_error(
        context,
        error,
        crate::modules::codes::INVALID_ADDRESS_FAMILY,
    )?;
    install_members(
        context,
        error,
        &[Member::Data(Key::Name("host"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[host],
    )?;
    install_members(
        context,
        error,
        &[Member::Data(Key::Name("port"), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[port],
    )?;
    Ok(error)
}

pub(crate) fn error(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let socket = args[0];
    let error = args[1];
    let destroy = get(context, socket, "destroy")?;
    context.call_rooted(destroy, socket, &[error])?;
    Ok(context.undefined())
}

pub(crate) fn get_default(
    context: &mut NativeContext<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let enabled = node_state(context).borrow().net.auto_select_family;
    Ok(context.boolean(enabled))
}
pub(crate) fn set_default(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = args.first().copied().unwrap_or_else(|| context.undefined());
    let Some(enabled) = context
        .rooted_value(value)
        .and_then(|value| value.as_bool())
    else {
        let error = super::util_shared_vm::argument_type_error(context, value, "value", "boolean")?;
        return Err(super::net_options_shared_vm::validator_error(
            context,
            error,
            crate::modules::codes::INVALID_ARG_TYPE,
        )?);
    };
    node_state(context).borrow_mut().net.auto_select_family = enabled;
    Ok(context.undefined())
}
