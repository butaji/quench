//! Socket ownership and the option, ALPN and native-owner lookups a TLS socket shares with its
//! physical transport.

use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};

pub(crate) fn owner(context: &mut NativeContext<'_>, socket: RootId) -> Result<u64, RootedError> {
    if let Some(id) = physical_owner(context, socket)? {
        return Ok(id);
    }
    let error = context.type_error_rooted("TLS socket has no native transport")?;
    Err(context.throw(error))
}
pub(crate) fn physical_owner(
    context: &mut NativeContext<'_>,
    socket: RootId,
) -> Result<Option<u64>, RootedError> {
    let shared = node_state(context);
    let sockets = shared
        .borrow()
        .net
        .sockets
        .iter()
        .map(|(id, socket)| (*id, socket.root))
        .collect::<Vec<_>>();
    for (id, candidate) in sockets {
        if context.strict_equal_rooted(candidate, socket)? {
            return Ok(Some(id));
        }
    }
    Ok(None)
}
pub(super) fn validate_alpn_wire(
    context: &mut NativeContext<'_>,
    protocols: &[u8],
) -> Result<(), RootedError> {
    let mut offset = 0;
    while offset < protocols.len() {
        let length = usize::from(protocols[offset]);
        if length == 0 || offset + 1 + length > protocols.len() {
            let error = context.type_error_rooted("Invalid ALPN protocol list")?;
            crate::modules::node_errors_shared_vm::decorate_type_error(
                context,
                error,
                crate::modules::codes::INVALID_ARG_VALUE,
            )?;
            return Err(context.throw(error));
        }
        offset += 1 + length;
    }
    Ok(())
}
pub(super) fn session_buffer(
    context: &mut NativeContext<'_>,
    bytes: &[u8],
) -> Result<RootId, RootedError> {
    let typed_array = context.uint8_array_rooted(bytes)?;
    let global = context.global_root()?;
    let key = context.string_rooted("Buffer");
    let buffer = context.get_property_rooted(global, key)?;
    let key = context.string_rooted("from");
    let from = context.get_property_rooted(buffer, key)?;
    context.call_rooted(from, buffer, &[typed_array])
}

pub(super) fn copy_options(
    context: &mut NativeContext<'_>,
    target: RootId,
    source: RootId,
) -> Result<(), RootedError> {
    if context
        .rooted_value(source)
        .is_some_and(|value| value.is_null() || value.is_undefined())
    {
        return Ok(());
    }
    for key in context.enumerable_own_keys_rooted(source, true, true)? {
        let value = context.get_property_rooted(source, key)?;
        install_members(
            context,
            target,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    Ok(())
}
/// The environment switch that turns off client certificate verification.
const ALLOW_UNAUTHORIZED_ENV: &str = "NODE_TLS_REJECT_UNAUTHORIZED";
/// The facade field that records the insecure-verification warning was emitted.
const ALLOW_UNAUTHORIZED_WARNED: &str = "allowUnauthorizedWarned";

/// Node's `getAllowUnauthorized()`: whether `NODE_TLS_REJECT_UNAUTHORIZED` is `'0'`, which
/// warns once per realm.
pub(super) fn allow_unauthorized(
    context: &mut NativeContext<'_>,
    api: RootId,
) -> Result<bool, RootedError> {
    let global = context.global_root()?;
    let process = get(context, global, "process")?;
    let env = get(context, process, "env")?;
    let value = get(context, env, ALLOW_UNAUTHORIZED_ENV)?;
    let allowed = context.string_text(value)?.as_deref() == Some("0");
    let warned = get(context, api, ALLOW_UNAUTHORIZED_WARNED)?;
    if allowed && !context.truthy_rooted(warned)? {
        let yes = context.boolean(true);
        let key = context.string_rooted(ALLOW_UNAUTHORIZED_WARNED);
        install_members(
            context,
            api,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::HIDDEN,
            &[yes],
        )?;
        let warning = context.string_rooted(
            "Setting the NODE_TLS_REJECT_UNAUTHORIZED environment variable to '0' makes TLS \
             connections and HTTPS requests insecure by disabling certificate verification.",
        );
        call_method(context, process, "emitWarning", &[warning])?;
    }
    Ok(allowed)
}
