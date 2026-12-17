//! The member bodies of the `tls` surface that are more than one call: the socket and server
//! constructors, the connection and listener handlers, and the session ticket keys.

use super::*;
use crate::modules::js::arg;
use crate::modules::node_errors_shared_vm::{plain_text_coded, ErrorClass};

/// The argument position of the `socket` in a server's rejection handler call.
const REJECTION_SOCKET_INDEX: usize = 2;

pub(super) fn construct_socket(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let undefined = c.undefined();
    let options = c.object_rooted()?;
    let given = arg(c, args, 1);
    if c.is_object_rooted(given)? {
        for key in c.enumerable_own_keys_rooted(given, true, true)? {
            let value = c.get_property_rooted(given, key)?;
            c.set_property_rooted(options, key, value, options)?;
        }
    }
    let target = c.new_target_rooted().unwrap_or(undefined);
    let first = arg(c, args, 0);
    crate::modules::tls_shared_vm::socket::construct(c, undefined, &[this, target, first, options])
}

pub(super) fn construct_server(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let undefined = c.undefined();
    let class = get_api(c, "serverConstructor")?;
    let initializes = c.is_object_rooted(this)? && c.instance_of_rooted(this, class)?;
    let target = c
        .new_target_rooted()
        .unwrap_or(if initializes { class } else { undefined });
    let (first, second) = (arg(c, args, 0), arg(c, args, 1));
    crate::modules::tls_shared_vm::server::construct(c, undefined, &[this, target, first, second])
}

pub(super) fn set_default_ca_certificates(c: &mut Context<'_>, value: RootId) -> Outcome {
    let undefined = c.undefined();
    let operation = c.string_rooted("setDefault");
    crate::modules::tls_shared_vm::discovery::ca_certificates(c, undefined, &[operation, value])?;
    let cache = get_api(c, "caCertificates")?;
    let key = c.string_rooted(DEFAULT_STORE);
    c.delete_property_rooted(cache, key)?;
    Ok(c.undefined())
}

pub(super) fn destroy_soon(c: &mut Context<'_>, this: RootId) -> Outcome {
    if truthy(c, this, "writable")? {
        call_method(c, this, "end", &[])?;
    }
    let finished = get(c, this, "writableFinished")?;
    if c.truthy_rooted(finished)? {
        call_method(c, this, "destroy", &[])?;
    } else {
        let event = c.string_rooted("finish");
        let destroy = get(c, this, "destroy")?;
        call_method(c, this, "once", &[event, destroy])?;
    }
    Ok(c.undefined())
}

pub(super) fn handle_timeout(c: &mut Context<'_>, this: RootId) -> Outcome {
    let error = c.error_rooted("TLS handshake timeout")?;
    crate::modules::node_errors_shared_vm::decorate_error(
        c,
        error,
        crate::modules::codes::TLS_HANDSHAKE_TIMEOUT,
    )?;
    call_method(c, this, "_emitTLSError", &[error])?;
    Ok(c.undefined())
}

pub(super) fn keylog_new_listener(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let name = arg(c, args, 0);
    if c.string_text(name)?.as_deref() == Some("keylog") {
        crate::modules::tls_shared_vm::socket::enable_keylog(c, this)?;
        let event = c.string_rooted("newListener");
        let listener = get_api(c, KEYLOG_NEW_LISTENER)?;
        call_method(c, this, "removeListener", &[event, listener])?;
    }
    Ok(c.undefined())
}

pub(super) fn server_socket_keylog(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let options = get(c, this, "_tlsOptions")?;
    let server = get(c, options, "server")?;
    let event = c.string_rooted("keylog");
    let line = arg(c, args, 0);
    call_method(c, server, "emit", &[event, line, this])?;
    Ok(c.undefined())
}

pub(super) fn server_rejection(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (error, event, socket) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, REJECTION_SOCKET_INDEX),
    );
    if c.string_text(event)?.as_deref() == Some("secureConnection") {
        call_method(c, socket, "destroy", &[error])?;
        return Ok(c.undefined());
    }
    let server = get_api(c, "serverConstructor")?;
    let prototype = get(c, server, "prototype")?;
    let parent = c.prototype_rooted(prototype)?;
    if !is_nullish(c, parent) {
        let global = c.global_root()?;
        let symbol = get(c, global, "Symbol")?;
        let key = c.string_rooted("nodejs.rejection");
        let key = call_method(c, symbol, "for", &[key])?;
        let inherited = c.get_property_rooted(parent, key)?;
        if c.is_callable_rooted(inherited)? {
            return c.call_rooted(inherited, this, &[error, event, socket]);
        }
    }
    let name = c.string_rooted("error");
    call_method(c, this, "emit", &[name, error])
}

pub(super) fn ticket_keys(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
    surface: Surface,
) -> Outcome {
    let credentials = get(c, this, "_sharedCreds")?;
    let inner = if is_nullish(c, credentials) {
        c.undefined()
    } else {
        get(c, credentials, "context")?
    };
    if is_nullish(c, inner) {
        let error = c.error_rooted("TLS server context is unavailable")?;
        crate::modules::node_errors_shared_vm::decorate_error(
            c,
            error,
            crate::modules::codes::TLS_INVALID_STATE,
        )?;
        return Err(c.throw(error));
    }
    if surface == Surface::SetTicketKeys {
        let keys = arg(c, args, 0);
        call_method(c, inner, "setTicketKeys", &[keys])
    } else {
        call_method(c, inner, "getTicketKeys", &[])
    }
}

pub(super) fn add_context(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let undefined = c.undefined();
    let (servername, secure) = (arg(c, args, 0), arg(c, args, 1));
    let Some(name) = c.string_text(servername)? else {
        let error = c.type_error_rooted("\"servername\" must be a string")?;
        return Err(c.throw(error));
    };
    let class = get_api(c, "SecureContext")?;
    let secure = if c.is_object_rooted(secure)? && c.instance_of_rooted(secure, class)? {
        secure
    } else {
        crate::modules::tls_shared_vm::facade::create(c, undefined, &[secure])?
    };
    let name = c.string_rooted(&name.to_lowercase());
    let entry = c.array_rooted(&[name, secure])?;
    let contexts = get(c, this, "_contexts")?;
    call_method(c, contexts, "push", &[entry])?;
    Ok(c.undefined())
}

pub(super) fn connect_end(c: &mut Context<'_>, this: RootId) -> Outcome {
    if truthy(c, this, "_hadError")? || truthy(c, this, "_secureEstablished")? {
        return Ok(c.undefined());
    }
    let yes = c.boolean(true);
    set(c, this, "_hadError", yes)?;
    let error = plain_text_coded(
        c,
        ErrorClass::Error,
        "ECONNRESET",
        "Client network socket disconnected before secure TLS connection was established",
    )?;
    connect_fields(c, this, error)?;
    call_method(c, this, "destroy", &[error])
}

pub(super) fn connect_error(c: &mut Context<'_>, this: RootId, error: RootId) -> Outcome {
    let reset = !is_nullish(c, error) && {
        let code = get(c, error, "code")?;
        c.string_text(code)?.as_deref() == Some("ECONNRESET")
    };
    if reset && !truthy(c, this, "_secureEstablished")? && !truthy(c, this, "_hadError")? {
        let yes = c.boolean(true);
        set(c, this, "_hadError", yes)?;
        connect_fields(c, this, error)?;
    }
    Ok(c.undefined())
}
