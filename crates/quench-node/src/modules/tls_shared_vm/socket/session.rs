//! Building a TLS session's native SSL object from its configuration and options.
use super::*;
use crate::modules::node_errors_shared_vm::ensure_built;

/// The SNI name at `position` with its secure context pointer, or `None` for a nameless entry.
fn server_name_entry(
    context: &mut NativeContext<'_>,
    contexts: RootId,
    position: usize,
) -> Result<Option<(String, usize)>, RootedError> {
    let entry_key = context.string_rooted(&position.to_string());
    let entry = context.get_property_rooted(contexts, entry_key)?;
    let name_key = context.string_rooted("0");
    let name = context.get_property_rooted(entry, name_key)?;
    let secure_key = context.string_rooted("1");
    let secure = context.get_property_rooted(entry, secure_key)?;
    let Some(name) = context.string_text(name)? else {
        return Ok(None);
    };
    let secure = get(context, secure, "context")?;
    let context_index = super::super::contexts::owner(context, secure)?;
    let pointer = node_state(context)
        .borrow_mut()
        .modules
        .tls_contexts
        .configuration(context_index)?
        .as_ptr() as usize;
    Ok(Some((name, pointer)))
}

/// The SNI names a server registered, each with its secure context pointer.
fn server_names(
    context: &mut NativeContext<'_>,
    options: RootId,
) -> Result<Vec<(String, usize)>, RootedError> {
    let mut server_names = Vec::new();
    let server_object = get(context, options, "server")?;
    if !context.truthy_rooted(server_object)? {
        return Ok(server_names);
    }
    let contexts = get(context, server_object, "_contexts")?;
    if !context.truthy_rooted(contexts)? {
        return Ok(server_names);
    }
    let length = get(context, contexts, "length")?;
    let length = context
        .rooted_value(length)
        .and_then(|value| value.as_number())
        .unwrap_or(0.0)
        .max(0.0) as usize;
    for position in 0..length {
        if let Some(entry) = server_name_entry(context, contexts, position)? {
            server_names.push(entry);
        }
    }
    Ok(server_names)
}

/// A native SSL object over the configuration at `index`.
fn new_ssl(context: &mut NativeContext<'_>, index: usize) -> Result<Ssl, RootedError> {
    let shared = node_state(context);
    let ssl = {
        let mut state = shared.borrow_mut();
        let configuration = state.modules.tls_contexts.configuration(index)?;
        // SSL_new retains SSL_CTX independently of the weak VM identity.
        let configuration = unsafe { SslContextRef::from_ptr(configuration.as_ptr()) };
        Ssl::new(configuration)
    }
    .map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))?;
    Ok(ssl)
}

pub(super) fn create_session(
    context: &mut NativeContext<'_>,
    socket: RootId,
    configuration: RootId,
    is_server: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let index = super::super::contexts::owner(context, configuration)?;
    let server = context.truthy_rooted(is_server)?;
    let server_names = if server {
        server_names(context, options)?
    } else {
        Vec::new()
    };
    let mut ssl = new_ssl(context, index)?;
    let announcements = super::super::contexts::announcements_index()
        .map_err(|error| super::super::parser_error(context, error))?;
    ssl.set_ex_data(*announcements, Default::default());
    if let Some(protocols) = encode_alpn_protocols(context, options)? {
        apply_alpn(context, &mut ssl, server, protocols)?;
    }
    if !server {
        apply_cached_session(context, &mut ssl, options)?;
    }
    if server {
        let index = super::super::contexts::server_names_index()
            .map_err(|error| RootedError::host(error.to_string()))?;
        ssl.set_ex_data(*index, server_names);
    }
    apply_servername(context, &mut ssl, options)?;
    // Node records certificate verification failures and authorizes after secure.
    let mode = verify_mode(context, options, server)?;
    ssl.set_verify_callback(mode, |_preverify, _store| true);
    let role = if server {
        crate::modules::net_shared_vm::encrypted::Role::Server
    } else {
        crate::modules::net_shared_vm::encrypted::Role::Client
    };
    super::super::sessions::register(context, socket, ssl, role)
}

/// Servers publish the ALPN list through ex data; clients offer it to the handshake.
fn apply_alpn(
    context: &mut NativeContext<'_>,
    ssl: &mut Ssl,
    server: bool,
    protocols: Vec<u8>,
) -> Result<(), RootedError> {
    if server {
        let index = super::super::contexts::alpn_protocols_index()
            .map_err(|error| super::super::parser_error(context, error))?;
        ssl.set_ex_data(*index, protocols);
        return Ok(());
    }
    ssl.set_alpn_protos(&protocols)
        .map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))
}

/// Resumes the cached client session, which the TLS Agent may share across connections.
fn apply_cached_session(
    context: &mut NativeContext<'_>,
    ssl: &mut Ssl,
    options: RootId,
) -> Result<(), RootedError> {
    let session = get(context, options, "session")?;
    let Some(bytes) = context.view_bytes_rooted(session) else {
        return Ok(());
    };
    let session = SslSession::from_der(&bytes)
        .map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))?;
    // Each SSL takes its own native ref to the cached session.
    unsafe { ssl.set_session(&session) }
        .map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))
}

fn apply_servername(
    context: &mut NativeContext<'_>,
    ssl: &mut Ssl,
    options: RootId,
) -> Result<(), RootedError> {
    let servername = get(context, options, "servername")?;
    if !context.truthy_rooted(servername)? {
        return Ok(());
    }
    let servername = context.to_string(servername)?;
    ssl.set_hostname(crate::modules::crypto_strings::null_terminated_prefix(
        &servername,
    ))
    .map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))
}

/// Node's peer verification: servers request and optionally require certificates; clients
/// keep OpenSSL's result so the JS layer can apply rejectUnauthorized.
fn verify_mode(
    context: &mut NativeContext<'_>,
    options: RootId,
    server: bool,
) -> Result<SslVerifyMode, RootedError> {
    if !server {
        // Preserve OpenSSL's verification result so Node can emit its normal
        // secure event and apply rejectUnauthorized in the JS layer.
        return Ok(SslVerifyMode::PEER);
    }
    let request = get(context, options, "requestCert")?;
    if !context.truthy_rooted(request)? {
        return Ok(SslVerifyMode::NONE);
    }
    let reject = get(context, options, "rejectUnauthorized")?;
    let mut mode = SslVerifyMode::PEER;
    if context.truthy_rooted(reject)? {
        mode |= SslVerifyMode::FAIL_IF_NO_PEER_CERT;
    }
    Ok(mode)
}

fn encode_alpn_protocols(
    context: &mut NativeContext<'_>,
    options: RootId,
) -> Result<Option<Vec<u8>>, RootedError> {
    let value = get(context, options, "ALPNProtocols")?;
    if context
        .rooted_value(value)
        .is_some_and(|value| value.is_null() || value.is_undefined())
    {
        return Ok(None);
    }
    if let Some(bytes) = context.view_bytes_rooted(value) {
        validate_alpn_wire(context, &bytes)?;
        return Ok(Some(bytes));
    }
    ensure_built(context.is_array_rooted(value)?, || {
        crate::modules::util_shared_vm::argument_type_error(
            context,
            value,
            "options.ALPNProtocols",
            "Array or ArrayBufferView",
        )
    })?;
    let length = get(context, value, "length")?;
    let length = context
        .rooted_value(length)
        .and_then(|value| value.as_number())
        .unwrap_or(0.0)
        .max(0.0) as usize;
    let mut wire = Vec::new();
    for index in 0..length {
        let key = context.string_rooted(&index.to_string());
        let item = context.get_property_rooted(value, key)?;
        push_alpn_protocol(context, item, &mut wire)?;
    }
    Ok(Some(wire))
}

/// Appends one protocol name in ALPN wire form: a length byte, then the bytes.
fn push_alpn_protocol(
    context: &mut NativeContext<'_>,
    item: RootId,
    wire: &mut Vec<u8>,
) -> Result<(), RootedError> {
    let Some(protocol) = context.string_text(item)? else {
        return Err(crate::modules::util_shared_vm::argument_type_error(
            context,
            item,
            "ALPNProtocols element",
            "string",
        )?);
    };
    let bytes = protocol.as_bytes();
    if bytes.is_empty() || bytes.len() > u8::MAX as usize {
        let error = context.type_error_rooted("Invalid ALPN protocol length")?;
        crate::modules::node_errors_shared_vm::decorate_type_error(
            context,
            error,
            crate::modules::codes::INVALID_ARG_VALUE,
        )?;
        return Err(context.throw(error));
    }
    wire.push(bytes.len() as u8);
    wire.extend_from_slice(bytes);
    Ok(())
}
