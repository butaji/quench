//! The OpenSSL method and the protocol-version bounds a `protocol` name selects.
use super::*;
use openssl::ssl::SslMethod;

/// The version bounds one method family implies.
enum Bounds {
    /// Caps the maximum and leaves the configured minimum.
    Ceiling(i32),
    /// Fixes both ends of the range.
    Range(i32, i32),
    /// Pins a single version.
    Pinned(i32),
}

fn family_bounds(family: &str) -> Option<Bounds> {
    Some(match family {
        "SSLv23" => Bounds::Ceiling(openssl_sys::TLS1_2_VERSION),
        "TLS" => Bounds::Range(0, openssl_sys::TLS1_3_VERSION),
        "TLSv1" => Bounds::Pinned(openssl_sys::TLS1_VERSION),
        "TLSv1_1" => Bounds::Pinned(openssl_sys::TLS1_1_VERSION),
        "TLSv1_2" => Bounds::Pinned(openssl_sys::TLS1_2_VERSION),
        _ => return None,
    })
}

/// Splits `<family>_server_method`, `<family>_client_method` or `<family>_method`; the role is
/// `Some(true)` for a client and `Some(false)` for a server.
fn split_method_name(name: &str) -> Option<(&str, Option<bool>)> {
    if let Some(family) = name.strip_suffix("_server_method") {
        return Some((family, Some(false)));
    }
    if let Some(family) = name.strip_suffix("_client_method") {
        return Some((family, Some(true)));
    }
    name.strip_suffix("_method").map(|family| (family, None))
}

fn invalid_method(
    context: &mut NativeContext<'_>,
    message: &str,
) -> Result<RootedError, RootedError> {
    let error = context.type_error_rooted(message)?;
    crate::modules::node_errors_shared_vm::decorate_type_error(
        context,
        error,
        crate::modules::codes::TLS_INVALID_PROTOCOL_METHOD,
    )?;
    Ok(context.throw(error))
}

/// The OpenSSL method and the (min, max) version bounds a `protocol` name selects.
pub(super) fn protocol_method(
    context: &mut NativeContext<'_>,
    name: Option<String>,
    min: i32,
    max: i32,
) -> Result<(SslMethod, i32, i32), RootedError> {
    let Some(name) = name else {
        return Ok((SslMethod::tls(), min, max));
    };
    let name = crate::modules::crypto_strings::null_terminated_prefix(&name);
    let Some((family, role)) = split_method_name(name) else {
        return Err(invalid_method(context, &format!("Unknown method: {name}"))?);
    };
    let method = match role {
        Some(true) => SslMethod::tls_client(),
        Some(false) => SslMethod::tls_server(),
        None => SslMethod::tls(),
    };
    let (min, max) = match family_bounds(family) {
        Some(Bounds::Ceiling(ceiling)) => (min, ceiling),
        Some(Bounds::Range(low, high)) => (low, high),
        Some(Bounds::Pinned(version)) => (version, version),
        None if matches!(family, "SSLv2" | "SSLv3") => {
            return Err(invalid_method(
                context,
                &format!("{family} methods disabled"),
            )?);
        }
        None => return Err(invalid_method(context, &format!("Unknown method: {name}"))?),
    };
    Ok((method, min, max))
}

pub(super) fn apply_protocol_bounds(
    context: &mut NativeContext<'_>,
    configuration: &SslContextBuilder,
    min: i32,
    max: i32,
) -> Result<(), RootedError> {
    // Protocol numbers and the SSL_CTX controls are owned by OpenSSL's layout.
    let success = unsafe {
        openssl_sys::SSL_CTX_set_min_proto_version(configuration.as_ptr(), min) == 1
            && openssl_sys::SSL_CTX_set_max_proto_version(configuration.as_ptr(), max) == 1
    };
    if success {
        Ok(())
    } else {
        Err(super::super::parser_error(
            context,
            openssl::error::ErrorStack::get(),
        ))
    }
}
