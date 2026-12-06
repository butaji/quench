//! TCP endpoint option setters and address queries that net handles expose.
use super::*;

const DEFAULT_KEEPALIVE_INTERVAL_SECONDS: u32 = 1;
const DEFAULT_KEEPALIVE_PROBE_COUNT: u32 = 10;
/// Argument positions of `setKeepAlive(enable, initialDelay, interval, count)`.
const KEEP_ALIVE_INTERVAL_ARG: usize = 2;
const KEEP_ALIVE_COUNT_ARG: usize = 3;

pub(super) fn tcp_option_owner(
    context: &mut NativeContext<'_>,
    receiver: RootId,
) -> Result<Option<u64>, RootedError> {
    let data = context.host_function_data()?;
    let handle = get(context, data, "1")?;
    if !context.strict_equal_rooted(receiver, handle)? {
        return Ok(None);
    }
    let id = get(context, data, "0")?;
    Ok(context
        .rooted_value(id)
        .and_then(|value| value.as_number())
        .map(|id| id as u64))
}
pub(super) fn option_result(
    context: &mut NativeContext<'_>,
    result: std::io::Result<()>,
) -> RootId {
    let code = result
        .err()
        .map_or(0, |error| -error.raw_os_error().unwrap_or(libc::EINVAL));
    context.number(f64::from(code))
}
fn unsigned_argument(context: &NativeContext<'_>, root: Option<RootId>) -> Option<u32> {
    root.and_then(|root| context.rooted_value(root))
        .and_then(|value| value.as_number())
        .filter(|number| {
            number.is_finite()
                && number.fract() == 0.0
                && (0.0..=f64::from(u32::MAX)).contains(number)
        })
        .map(|number| number as u32)
}
pub(crate) fn set_no_delay(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(id) = tcp_option_owner(context, receiver)? else {
        return Ok(context.number(-f64::from(libc::EBADF)));
    };
    let enabled = args
        .first()
        .and_then(|root| context.rooted_value(*root))
        .and_then(|value| value.as_bool())
        == Some(true);
    let shared = node_state(context);
    let result =
        crate::modules::net_shared_vm::tcp_no_delay(&mut shared.borrow_mut().tcp, id, enabled);
    Ok(option_result(context, result))
}
pub(crate) fn set_keep_alive(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(id) = tcp_option_owner(context, receiver)? else {
        return Ok(context.number(-f64::from(libc::EBADF)));
    };
    let input = args.first().copied().unwrap_or_else(|| context.undefined());
    let mask = context.number(crate::modules::net_socket_options::SIGNED_INTEGER_MASK);
    let enabled =
        context.arithmetic_rooted(quench_runtime::NativeArithmetic::BitwiseAnd, input, mask)?;
    let enabled = context
        .rooted_value(enabled)
        .and_then(|value| value.as_number())
        .unwrap_or(0.0)
        != 0.0;
    let delay = args
        .get(1)
        .and_then(|root| context.rooted_value(*root))
        .and_then(|value| value.as_number())
        .unwrap_or(0.0) as i32 as u32;
    let options = crate::modules::net_shared_vm::TcpKeepAlive {
        enabled,
        delay,
        interval: unsigned_argument(context, args.get(KEEP_ALIVE_INTERVAL_ARG).copied())
            .unwrap_or(DEFAULT_KEEPALIVE_INTERVAL_SECONDS),
        count: unsigned_argument(context, args.get(KEEP_ALIVE_COUNT_ARG).copied())
            .unwrap_or(DEFAULT_KEEPALIVE_PROBE_COUNT),
    };
    let shared = node_state(context);
    let result =
        crate::modules::net_shared_vm::tcp_keep_alive(&mut shared.borrow_mut().tcp, id, options);
    Ok(option_result(context, result))
}

pub(crate) fn set_type_of_service(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(id) = tcp_option_owner(context, receiver)? else {
        return Ok(context.number(-f64::from(libc::EBADF)));
    };
    let tos = args
        .first()
        .and_then(|root| context.rooted_value(*root))
        .and_then(|value| value.as_number())
        .filter(|value| {
            value.is_finite() && value.fract() == 0.0 && (0.0..=f64::from(u8::MAX)).contains(value)
        })
        .unwrap_or(0.0) as u8;
    let shared = node_state(context);
    let result = crate::modules::net_shared_vm::tcp_set_type_of_service(
        &mut shared.borrow_mut().tcp,
        id,
        tos,
    );
    Ok(option_result(context, result))
}

pub(crate) fn get_type_of_service(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(id) = tcp_option_owner(context, receiver)? else {
        return Ok(context.number(0.0));
    };
    let shared = node_state(context);
    let value = crate::modules::net_shared_vm::tcp_get_type_of_service(&shared.borrow().tcp, id)
        .unwrap_or(0);
    Ok(context.number(f64::from(value)))
}

pub(crate) fn get_sock_name(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    socket_name(context, receiver, args, false)
}
pub(crate) fn get_peer_name(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    socket_name(context, receiver, args, true)
}
fn socket_name(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    args: &[RootId],
    peer: bool,
) -> Result<RootId, RootedError> {
    let Some(id) = tcp_option_owner(context, receiver)? else {
        return Ok(context.number(-f64::from(libc::EBADF)));
    };
    let shared = node_state(context);
    let address = crate::modules::net_shared_vm::socket_address(&shared.borrow().tcp, id, peer);
    match address {
        Ok(address) => {
            let out = args.first().copied().unwrap_or_else(|| context.undefined());
            let value = context.string_rooted(&address.ip().to_string());
            set(context, out, "address", value)?;
            let value = context.string_rooted(if address.is_ipv4() { "IPv4" } else { "IPv6" });
            set(context, out, "family", value)?;
            let value = context.number(f64::from(address.port()));
            set(context, out, "port", value)?;
            Ok(context.number(0.0))
        }
        Err(error) => Ok(option_result(context, Err(error))),
    }
}
