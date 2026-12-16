//! Cipher, protocol version, Diffie-Hellman, session and ticket-key settings of a `SecureContext`.
use super::*;
use crate::modules::node_errors_shared_vm::ensure;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_plain_coded};

/// `SSL_CTRL_GET_TLSEXT_TICKET_KEYS` from OpenSSL's `ssl.h`.
const SSL_CTRL_GET_TLSEXT_TICKET_KEYS: i32 = 58;
/// `SSL_CTRL_SET_TLSEXT_TICKET_KEYS` from OpenSSL's `ssl.h`.
const SSL_CTRL_SET_TLSEXT_TICKET_KEYS: i32 = 59;
/// The ticket key name, shared by Node's and OpenSSL's layouts.
const TICKET_NAME_LENGTH: usize = 16;
/// The HMAC and AES keys of Node's 48-byte ticket key set.
const TICKET_HALF_LENGTH: usize = 16;
/// The HMAC and AES keys of OpenSSL 3.5's ticket key set.
const OPENSSL_HALF_LENGTH: usize = 32;
/// The end of Node's HMAC key, and so of the name and HMAC keys copied into OpenSSL's layout.
const NODE_HMAC_END: usize = TICKET_NAME_LENGTH + TICKET_HALF_LENGTH;
/// The start of OpenSSL's AES key, after the name and its 32-byte HMAC key.
const OPENSSL_AES_START: usize = TICKET_NAME_LENGTH + OPENSSL_HALF_LENGTH;
/// The length of OpenSSL 3.5's ticket key set: a name, then 32-byte HMAC and AES keys.
const OPENSSL_TICKET_KEYS_LENGTH: usize =
    TICKET_NAME_LENGTH + OPENSSL_HALF_LENGTH + OPENSSL_HALF_LENGTH;

/// `setCiphers`, `setCipherSuites`, `setSigalgs` and `setECDHCurve`: one cipher, signature or group policy.
pub(super) fn set_cipher_policy(
    context: &mut NativeContext<'_>,
    op: &Operation<'_>,
) -> Result<RootId, RootedError> {
    let value = context
        .string_text(op.value)?
        .ok_or_else(|| RootedError::host("TLS native configuration requires a string"))?;
    let value = crate::modules::crypto_strings::null_terminated_prefix(&value);
    let result = {
        let mut state = op.shared.borrow_mut();
        let configuration = state.modules.tls_contexts.configuration(op.index)?;
        cipher_policy(configuration, op.action, value)
    };
    if let Err(error) = result {
        // OpenSSL sslerr.h: deliberately clearing TLS 1.2 ciphers is
        // the sole ignored setter error in Node's native binding.
        const SSL_R_NO_CIPHER_MATCH: i32 = 185;
        let cleared = op.action == "setCiphers"
            && value.is_empty()
            && error
                .errors()
                .first()
                .is_some_and(|error| error.reason_code() == SSL_R_NO_CIPHER_MATCH);
        ensure(!cleared, || {
            if op.action == "setECDHCurve" {
                throw_plain_coded(
                    context,
                    ErrorClass::Error,
                    crate::modules::codes::CRYPTO_OPERATION_FAILED,
                    "Failed to set ECDH curve",
                )
            } else {
                crate::modules::crypto_error_shared_vm::decorated(context, error)
            }
        })?;
    }
    Ok(context.undefined())
}

/// The OpenSSL setter behind one cipher, signature or group policy action.
fn cipher_policy(
    configuration: &mut openssl::ssl::SslContextBuilder,
    action: &str,
    value: &str,
) -> Result<(), openssl::error::ErrorStack> {
    match action {
        "setCiphers" => configuration.set_cipher_list(value),
        "setCipherSuites" => configuration.set_ciphersuites(value),
        "setSigalgs" => configuration.set_sigalgs_list(value),
        "setECDHCurve" if value == "auto" => Ok(()),
        _ => configuration.set_groups_list(value),
    }
}

/// `setMinProto` and `setMaxProto`: the lowest or highest TLS version the context negotiates.
pub(super) fn set_protocol_version(
    context: &mut NativeContext<'_>,
    op: &Operation<'_>,
) -> Result<RootId, RootedError> {
    let version = context
        .rooted_value(op.value)
        .and_then(|value| value.as_number())
        .ok_or_else(|| RootedError::host("TLS version requires an integer"))?
        as i32;
    let success = {
        let mut state = op.shared.borrow_mut();
        let configuration = state.modules.tls_contexts.configuration(op.index)?;
        unsafe {
            if op.action == "setMinProto" {
                openssl_sys::SSL_CTX_set_min_proto_version(configuration.as_ptr(), version)
            } else {
                openssl_sys::SSL_CTX_set_max_proto_version(configuration.as_ptr(), version)
            }
        }
    };
    if success != 1 {
        return Err(super::super::parser_error(
            context,
            openssl::error::ErrorStack::get(),
        ));
    }
    Ok(context.undefined())
}

/// `setDHParam`: enables automatic DH parameters, or installs the PEM parameters after checking their size.
pub(super) fn set_dh_param(
    context: &mut NativeContext<'_>,
    op: &Operation<'_>,
) -> Result<RootId, RootedError> {
    if context
        .rooted_value(op.value)
        .and_then(|value| value.as_bool())
        == Some(true)
    {
        automatic_dh(op)?;
        Ok(context.undefined())
    } else {
        explicit_dh(context, op)
    }
}

/// Enables OpenSSL's automatic Diffie-Hellman parameter selection.
fn automatic_dh(op: &Operation<'_>) -> Result<(), RootedError> {
    let mut state = op.shared.borrow_mut();
    let configuration = state.modules.tls_contexts.configuration(op.index)?;
    let success = unsafe { openssl_sys::SSL_CTX_set_dh_auto(configuration.as_ptr(), 1) };
    if success != 1 {
        return Err(RootedError::host("automatic DH configuration failed"));
    }
    Ok(())
}

/// Installs explicit DH parameters from a PEM value of at least the minimum size.
fn explicit_dh(context: &mut NativeContext<'_>, op: &Operation<'_>) -> Result<RootId, RootedError> {
    const MINIMUM_DH_BITS: i32 = 1024;
    const RECOMMENDED_DH_BITS: i32 = 2048;
    let bytes = super::super::material_bytes(context, op.value, "options.dhparam")?;
    // Node deliberately discards malformed/non-DH parameter PEMs.
    let Ok(dh) = openssl::dh::Dh::params_from_pem(&bytes) else {
        return Ok(context.undefined());
    };
    let bits = dh.prime_p().num_bits();
    if bits < MINIMUM_DH_BITS {
        let error = context.type_error_rooted("DH parameter is less than 1024 bits")?;
        crate::modules::node_errors_shared_vm::decorate_type_error(
            context,
            error,
            crate::modules::codes::INVALID_ARG_VALUE,
        )?;
        return Err(context.throw(error));
    }
    let result = op
        .shared
        .borrow_mut()
        .modules
        .tls_contexts
        .configuration(op.index)?
        .set_tmp_dh(&dh);
    let message = "Error setting temp DH parameter";
    result.map_err(|_| {
        throw_plain_coded(
            context,
            ErrorClass::Error,
            crate::modules::codes::CRYPTO_OPERATION_FAILED,
            message,
        )
    })?;
    if bits < RECOMMENDED_DH_BITS {
        return Ok(context.string_rooted("DH parameter is less than 2048 bits"));
    }
    Ok(context.undefined())
}

/// `setSessionIdContext`: the identifier that scopes resumable sessions.
pub(super) fn set_session_id_context(
    context: &mut NativeContext<'_>,
    op: &Operation<'_>,
) -> Result<RootId, RootedError> {
    let bytes = context
        .string_text(op.value)?
        .ok_or_else(|| RootedError::host("TLS session identifier requires a string"))?
        .into_bytes();
    let result = op
        .shared
        .borrow_mut()
        .modules
        .tls_contexts
        .configuration(op.index)?
        .set_session_id_context(&bytes);
    result.map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))?;
    Ok(context.undefined())
}

/// `setSessionTimeout`: the lifetime of resumable sessions, in seconds.
pub(super) fn set_session_timeout(
    context: &mut NativeContext<'_>,
    op: &Operation<'_>,
) -> Result<RootId, RootedError> {
    let timeout = context
        .rooted_value(op.value)
        .and_then(|value| value.as_number())
        .ok_or_else(|| RootedError::host("TLS timeout requires an integer"))?
        as std::ffi::c_long;
    let mut state = op.shared.borrow_mut();
    let configuration = state.modules.tls_contexts.configuration(op.index)?;
    unsafe {
        SSL_CTX_set_timeout(configuration.as_ptr(), timeout);
    }
    Ok(context.undefined())
}

/// `setTicketKeys`: installs Node's 48-byte session ticket key set into OpenSSL's layout.
pub(super) fn set_ticket_keys(
    context: &mut NativeContext<'_>,
    op: &Operation<'_>,
) -> Result<RootId, RootedError> {
    let Some(bytes) = context.view_bytes_rooted(op.value) else {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            context, op.value, "keys", "Buffer",
        )?);
    };
    if bytes.len() != TICKET_KEYS_LENGTH {
        // Node validates this with an assertion after accepting any
        // ArrayBuffer view (Buffer, TypedArray, or DataView).
        let error = context.error_rooted("Session ticket keys must be a 48-byte buffer")?;
        return Err(context.throw(error));
    }
    let key_len = ticket_key_layout(op)?;
    let mut openssl_keys = openssl_ticket_keys(&bytes, key_len);
    let result = ticket_keys_ctrl(op, SSL_CTRL_SET_TLSEXT_TICKET_KEYS, &mut openssl_keys)?;
    if result != 1 {
        return Err(super::super::parser_error(
            context,
            openssl::error::ErrorStack::get(),
        ));
    }
    Ok(context.undefined())
}

/// `getTicketKeys`: projects OpenSSL's ticket key layout back to Node's public 48-byte key set.
pub(super) fn get_ticket_keys(
    context: &mut NativeContext<'_>,
    op: &Operation<'_>,
) -> Result<RootId, RootedError> {
    let key_len = ticket_key_layout(op)?;
    let mut openssl_keys = vec![0u8; key_len];
    let result = ticket_keys_ctrl(op, SSL_CTRL_GET_TLSEXT_TICKET_KEYS, &mut openssl_keys)?;
    if result != 1 {
        return Err(super::super::parser_error(
            context,
            openssl::error::ErrorStack::get(),
        ));
    }
    let public_keys = public_ticket_keys(openssl_keys, key_len);
    let values: Vec<_> = public_keys
        .iter()
        .map(|byte| context.number(*byte as f64))
        .collect();
    let array = context.array_rooted(&values)?;
    let global = context.global_root()?;
    let buffer = get(context, global, "Buffer")?;
    let from = get(context, buffer, "from")?;
    context.call_rooted(from, buffer, &[array])
}

/// The ticket key layout OpenSSL reports for `op`'s configuration: Node's 48 bytes or OpenSSL 3.5's 80.
fn ticket_key_layout(op: &Operation<'_>) -> Result<usize, RootedError> {
    let mut state = op.shared.borrow_mut();
    let configuration = state.modules.tls_contexts.configuration(op.index)?;
    let key_len = unsafe {
        openssl_sys::SSL_CTX_ctrl(
            configuration.as_ptr(),
            SSL_CTRL_GET_TLSEXT_TICKET_KEYS,
            0,
            std::ptr::null_mut(),
        ) as usize
    };
    if matches!(key_len, TICKET_KEYS_LENGTH | OPENSSL_TICKET_KEYS_LENGTH) {
        Ok(key_len)
    } else {
        Err(RootedError::host("unsupported OpenSSL ticket key layout"))
    }
}

/// Runs an `SSL_CTX_ctrl` ticket-key command over `keys` and returns OpenSSL's result.
fn ticket_keys_ctrl(
    op: &Operation<'_>,
    command: i32,
    keys: &mut [u8],
) -> Result<std::ffi::c_long, RootedError> {
    let mut state = op.shared.borrow_mut();
    let configuration = state.modules.tls_contexts.configuration(op.index)?;
    let result = unsafe {
        openssl_sys::SSL_CTX_ctrl(
            configuration.as_ptr(),
            command,
            keys.len() as _,
            keys.as_mut_ptr().cast(),
        )
    };
    Ok(result)
}

/// Zero-extends Node's key set into OpenSSL's layout: the name, then the HMAC and AES keys.
fn openssl_ticket_keys(bytes: &[u8], key_len: usize) -> Vec<u8> {
    let mut openssl_keys = vec![0u8; key_len];
    if key_len == TICKET_KEYS_LENGTH {
        openssl_keys.copy_from_slice(bytes);
    } else {
        openssl_keys[..TICKET_NAME_LENGTH].copy_from_slice(&bytes[..TICKET_NAME_LENGTH]);
        openssl_keys[TICKET_NAME_LENGTH..NODE_HMAC_END]
            .copy_from_slice(&bytes[TICKET_NAME_LENGTH..NODE_HMAC_END]);
        openssl_keys[OPENSSL_AES_START..OPENSSL_AES_START + TICKET_HALF_LENGTH]
            .copy_from_slice(&bytes[NODE_HMAC_END..TICKET_KEYS_LENGTH]);
    }
    openssl_keys
}

/// Drops the zero-extended tails of OpenSSL's layout when it is projected to Node's key format.
fn public_ticket_keys(openssl_keys: Vec<u8>, key_len: usize) -> Vec<u8> {
    if key_len == TICKET_KEYS_LENGTH {
        openssl_keys
    } else {
        openssl_keys[..TICKET_NAME_LENGTH]
            .iter()
            .chain(&openssl_keys[TICKET_NAME_LENGTH..NODE_HMAC_END])
            .chain(&openssl_keys[OPENSSL_AES_START..OPENSSL_AES_START + TICKET_HALF_LENGTH])
            .copied()
            .collect()
    }
}
