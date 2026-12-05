//! The ALPN conversion of the `tls` surface: `convertALPNProtocols` turns a list of protocol
//! names, or a wire buffer already in that form, into the length-prefixed wire protocols.

use super::*;

/// The largest ALPN protocol name, in bytes.
const MAX_ALPN_PROTOCOL: usize = u8::MAX as usize;

fn alpn_value_error(c: &mut Context<'_>, value: RootId, reason: &str) -> RootedError {
    let shown = match crate::modules::util_shared_vm::internal_inspect(c)
        .and_then(|inspect| {
            let undefined = c.undefined();
            c.call_rooted(inspect, undefined, &[value])
        })
        .and_then(|shown| c.to_string(shown))
    {
        Ok(shown) => shown,
        Err(error) => return error,
    };
    match c.type_error_rooted(&format!(
        "The argument 'ALPNProtocols' {reason}. Received {shown}"
    )) {
        Ok(error) => match crate::modules::node_errors_shared_vm::decorate_type_error(
            c,
            error,
            crate::modules::codes::INVALID_ARG_VALUE,
        ) {
            Ok(()) => c.throw(error),
            Err(failure) => failure,
        },
        Err(failure) => failure,
    }
}

/// `convertALPNProtocols(protocols, out)`: the wire form, as `out.ALPNProtocols`.
pub(super) fn convert_alpn_protocols(
    c: &mut Context<'_>,
    protocols: RootId,
    out: RootId,
) -> Result<(), RootedError> {
    if c.is_array_rooted(protocols)? {
        return convert_protocol_list(c, protocols, out);
    }
    if let Some(bytes) = c.view_bytes_rooted(protocols) {
        let buffer = crate::modules::buffer_shared_vm::from_vec(c, bytes.clone())?;
        let mut offset = 0;
        while offset < bytes.len() {
            let length = usize::from(bytes[offset]);
            if length == 0 {
                return Err(alpn_value_error(
                    c,
                    buffer,
                    "must not contain zero-length protocol",
                ));
            }
            if offset + 1 + length > bytes.len() {
                return Err(alpn_value_error(c, buffer, "contains truncated protocol"));
            }
            offset += 1 + length;
        }
        return set(c, out, "ALPNProtocols", buffer);
    }
    Ok(())
}

/// The wire form of an array of protocol names, each at most `MAX_ALPN_PROTOCOL` bytes.
fn convert_protocol_list(
    c: &mut Context<'_>,
    protocols: RootId,
    out: RootId,
) -> Result<(), RootedError> {
    let mut wire = Vec::new();
    for (index, protocol) in c
        .array_like_values_rooted(protocols)?
        .into_iter()
        .enumerate()
    {
        let text = c.to_string(protocol)?;
        let length = text.len();
        if length == 0 {
            return Err(alpn_value_error(
                c,
                protocol,
                &format!("at index {index} must be a non-empty string"),
            ));
        }
        if length > MAX_ALPN_PROTOCOL {
            let error = c.range_error_rooted(&format!(
                "The byte length of the protocol at index {index} exceeds the maximum length. It must be <= {MAX_ALPN_PROTOCOL}. Received {length}"
            ))?;
            crate::modules::node_errors_shared_vm::decorate_range_error(
                c,
                error,
                crate::modules::codes::OUT_OF_RANGE,
            )?;
            return Err(c.throw(error));
        }
        wire.push(length as u8);
        wire.extend_from_slice(text.as_bytes());
    }
    let buffer = crate::modules::buffer_shared_vm::from_vec(c, wire)?;
    set(c, out, "ALPNProtocols", buffer)
}
