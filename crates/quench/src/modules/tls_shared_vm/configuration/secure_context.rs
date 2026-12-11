//! Node's `configSecureContext`: the trust, identity, cipher and session options applied to a
//! native context, in Node's option order.
use super::*;

/// Node's `configSecureContext(context, options)` (lib/internal/tls/secure-context.js):
/// the trust, identity, cipher and session options applied to a native context.
pub(super) fn configure_secure_context(
    context: &mut NativeContext<'_>,
    inner: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let passphrase = get(context, options, "passphrase")?;
    configure_trust_and_keys(context, inner, options, passphrase)?;
    configure_cipher_policy(context, inner, options)?;
    configure_crl(context, inner, options)?;
    configure_session_id_context(context, inner, options)?;
    configure_pfx(context, inner, options, passphrase)?;
    configure_client_session(context, inner, options)
}

fn configure_trust_and_keys(
    context: &mut NativeContext<'_>,
    inner: RootId,
    options: RootId,
    passphrase: RootId,
) -> Result<(), RootedError> {
    configure_ca(context, inner, options)?;
    configure_cert(context, inner, options)?;
    configure_keys(context, inner, options, passphrase)
}

fn configure_ca(
    context: &mut NativeContext<'_>,
    inner: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let ca = get(context, options, "ca")?;
    if !context.truthy_rooted(ca)? {
        return call_method(context, inner, "addRootCerts", &[]).map(drop);
    }
    for certificate in list(context, ca)? {
        validate_material(context, "options.ca", certificate)?;
        call_method(context, inner, "addCACert", &[certificate])?;
    }
    Ok(())
}

fn configure_cert(
    context: &mut NativeContext<'_>,
    inner: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let cert = get(context, options, "cert")?;
    if !context.truthy_rooted(cert)? {
        return Ok(());
    }
    for certificate in list(context, cert)? {
        validate_material(context, "options.cert", certificate)?;
        call_method(context, inner, "setCert", &[certificate])?;
    }
    Ok(())
}

fn configure_keys(
    context: &mut NativeContext<'_>,
    inner: RootId,
    options: RootId,
    passphrase: RootId,
) -> Result<(), RootedError> {
    let key = get(context, options, "key")?;
    if !context.truthy_rooted(key)? {
        return Ok(());
    }
    let (keys, array) = key_values(context, key)?;
    for value in keys {
        let (pem, pass) = key_pem_and_pass(context, value, array, passphrase)?;
        validate_material(context, "options.key", pem)?;
        if !absent(context, pass) {
            validate_string(context, pass, "options.passphrase")?;
        }
        call_method(context, inner, "setKey", &[pem, pass])?;
    }
    Ok(())
}

/// The key entries of `options.key` and whether they came as an array.
fn key_values(
    context: &mut NativeContext<'_>,
    key: RootId,
) -> Result<(Vec<RootId>, bool), RootedError> {
    let keys = if context.is_array_rooted(key)? {
        context.array_like_values_rooted(key)?
    } else {
        vec![key]
    };
    let array = context.is_array_rooted(key)?;
    Ok((keys, array))
}

/// The PEM and passphrase of one key entry; an object entry may carry its own.
fn key_pem_and_pass(
    context: &mut NativeContext<'_>,
    value: RootId,
    array: bool,
    passphrase: RootId,
) -> Result<(RootId, RootId), RootedError> {
    if !array || !context.is_object_rooted(value)? {
        return Ok((value, passphrase));
    }
    let pem = get(context, value, "pem")?;
    let pem = if context
        .rooted_value(pem)
        .is_some_and(|value| value.is_undefined())
    {
        value
    } else {
        pem
    };
    let pass = get(context, value, "passphrase")?;
    let pass = if context
        .rooted_value(pass)
        .is_some_and(|value| value.is_undefined())
    {
        passphrase
    } else {
        pass
    };
    Ok((pem, pass))
}

fn configure_cipher_policy(
    context: &mut NativeContext<'_>,
    inner: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    configure_sigalgs(context, inner, options)?;
    configure_ciphers(context, inner, options)?;
    configure_ecdh_curve(context, inner, options)?;
    configure_dhparam(context, inner, options)
}

fn configure_sigalgs(
    context: &mut NativeContext<'_>,
    inner: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let sigalgs = get(context, options, "sigalgs")?;
    if absent(context, sigalgs) {
        return Ok(());
    }
    validate_string(context, sigalgs, "options.sigalgs")?;
    if context.string_text(sigalgs)?.as_deref() == Some("") {
        return Err(crate::modules::util_shared_vm::argument_value_error(
            context,
            sigalgs,
            "options.sigalgs",
            "is invalid",
        )?);
    }
    call_method(context, inner, "setSigalgs", &[sigalgs])?;
    Ok(())
}

fn configure_ciphers(
    context: &mut NativeContext<'_>,
    inner: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let ciphers = get(context, options, "ciphers")?;
    if !absent(context, ciphers) {
        validate_string(context, ciphers, "options.ciphers")?;
    }
    let ciphers_text = cipher_list_text(context, ciphers)?;
    let (suites, cipher_list) = split_cipher_list(context, &ciphers_text)?;
    install_cipher_suites(context, inner, &suites)?;
    install_cipher_list(context, inner, &cipher_list)
}

/// The cipher list of `options.ciphers`, or Node's default cipher list when it is absent or empty.
fn cipher_list_text(
    context: &mut NativeContext<'_>,
    ciphers: RootId,
) -> Result<String, RootedError> {
    match context
        .string_text(ciphers)?
        .filter(|text| !text.is_empty())
    {
        Some(text) => Ok(text),
        None => {
            let api = super::super::facade::install(context)?;
            let module = get(context, api, "module")?;
            let default = get(context, module, "DEFAULT_CIPHERS")?;
            Ok(context.to_string(default)?)
        }
    }
}

/// Splits a cipher list into its TLS 1.3 suites and its TLS 1.2 ciphers; a list with neither is
/// invalid.
fn split_cipher_list(
    context: &mut NativeContext<'_>,
    ciphers_text: &str,
) -> Result<(String, String), RootedError> {
    let (suites, cipher_list): (Vec<&str>, Vec<&str>) = ciphers_text
        .split(':')
        .filter(|cipher| !cipher.is_empty())
        .partition(|cipher| cipher.starts_with(TLS13_SUITE_PREFIX));
    let (suites, cipher_list) = (suites.join(":"), cipher_list.join(":"));
    if suites.is_empty() && cipher_list.is_empty() {
        let parts = ciphers_text
            .split(':')
            .map(|part| context.string_rooted(part))
            .collect::<Vec<_>>();
        let parts = context.array_rooted(&parts)?;
        return Err(crate::modules::util_shared_vm::argument_value_error(
            context,
            parts,
            "options.ciphers",
            "is invalid",
        )?);
    }
    Ok((suites, cipher_list))
}

fn install_cipher_suites(
    context: &mut NativeContext<'_>,
    inner: RootId,
    suites: &str,
) -> Result<(), RootedError> {
    if !suites.is_empty() {
        let suites = context.string_rooted(suites);
        call_method(context, inner, "setCipherSuites", &[suites])?;
    }
    Ok(())
}

fn install_cipher_list(
    context: &mut NativeContext<'_>,
    inner: RootId,
    cipher_list: &str,
) -> Result<(), RootedError> {
    let list_root = context.string_rooted(cipher_list);
    call_method(context, inner, "setCiphers", &[list_root])?;
    if cipher_list.is_empty() {
        raise_minimum_protocol_to_tls13(context, inner)?;
    }
    Ok(())
}

/// With no cipher list the TLS 1.3 suites stay available: a TLS 1.2 floor is lifted to 1.3
/// when the context allows both.
fn raise_minimum_protocol_to_tls13(
    context: &mut NativeContext<'_>,
    inner: RootId,
) -> Result<(), RootedError> {
    let minimum = call_method(context, inner, "getMinProto", &[])?;
    let maximum = call_method(context, inner, "getMaxProto", &[])?;
    let minimum = context.to_number(minimum)?;
    let maximum = context.to_number(maximum)?;
    if minimum < f64::from(openssl_sys::TLS1_3_VERSION)
        && maximum > f64::from(openssl_sys::TLS1_2_VERSION)
    {
        let version = context.number(f64::from(openssl_sys::TLS1_3_VERSION));
        call_method(context, inner, "setMinProto", &[version])?;
    }
    Ok(())
}

fn configure_ecdh_curve(
    context: &mut NativeContext<'_>,
    inner: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let curve = get(context, options, "ecdhCurve")?;
    let curve = if context
        .rooted_value(curve)
        .is_some_and(|value| value.is_undefined())
    {
        context.string_rooted("auto")
    } else {
        curve
    };
    validate_string(context, curve, "options.ecdhCurve")?;
    call_method(context, inner, "setECDHCurve", &[curve])?;
    Ok(())
}

fn configure_dhparam(
    context: &mut NativeContext<'_>,
    inner: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let dhparam = get(context, options, "dhparam")?;
    if absent(context, dhparam) {
        return Ok(());
    }
    validate_material(context, "options.dhparam", dhparam)?;
    let value = if context.string_text(dhparam)?.as_deref() == Some("auto") {
        context.boolean(true)
    } else {
        dhparam
    };
    let warning = call_method(context, inner, "setDHParam", &[value])?;
    if context.truthy_rooted(warning)? {
        emit_security_warning(context, warning)?;
    }
    Ok(())
}

fn emit_security_warning(
    context: &mut NativeContext<'_>,
    warning: RootId,
) -> Result<(), RootedError> {
    let process = context.global_root()?;
    let process = get(context, process, "process")?;
    let kind = context.string_rooted("SecurityWarning");
    call_method(context, process, "emitWarning", &[warning, kind])?;
    Ok(())
}

fn configure_crl(
    context: &mut NativeContext<'_>,
    inner: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let crl = get(context, options, "crl")?;
    if absent(context, crl) {
        return Ok(());
    }
    for value in list(context, crl)? {
        validate_material(context, "options.crl", value)?;
        call_method(context, inner, "addCRL", &[value])?;
    }
    Ok(())
}

fn configure_session_id_context(
    context: &mut NativeContext<'_>,
    inner: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let session_id_context = get(context, options, "sessionIdContext")?;
    if absent(context, session_id_context) {
        return Ok(());
    }
    validate_string(context, session_id_context, "options.sessionIdContext")?;
    call_method(context, inner, "setSessionIdContext", &[session_id_context])?;
    Ok(())
}

fn configure_pfx(
    context: &mut NativeContext<'_>,
    inner: RootId,
    options: RootId,
    passphrase: RootId,
) -> Result<(), RootedError> {
    let pfx = get(context, options, "pfx")?;
    if absent(context, pfx) {
        return Ok(());
    }
    let array = context.is_array_rooted(pfx)?;
    for value in list(context, pfx)? {
        let (raw, pass) = pfx_entry(context, value, array, passphrase)?;
        load_pfx(context, inner, raw, pass, array)?;
    }
    Ok(())
}

/// The archive bytes and passphrase of one `pfx` entry; an object entry may carry its own.
fn pfx_entry(
    context: &mut NativeContext<'_>,
    value: RootId,
    array: bool,
    passphrase: RootId,
) -> Result<(RootId, RootId), RootedError> {
    if !array {
        return Ok((value, passphrase));
    }
    let buffer = get(context, value, "buf")?;
    let raw = if context.truthy_rooted(buffer)? {
        buffer
    } else {
        value
    };
    let pass = get(context, value, "passphrase")?;
    let pass = if context.truthy_rooted(pass)? {
        pass
    } else {
        passphrase
    };
    Ok((raw, pass))
}

fn load_pfx(
    context: &mut NativeContext<'_>,
    inner: RootId,
    raw: RootId,
    pass: RootId,
    array: bool,
) -> Result<(), RootedError> {
    if absent(context, pass) || (!array && !context.truthy_rooted(pass)?) {
        call_method(context, inner, "loadPKCS12", &[raw])?;
    } else {
        call_method(context, inner, "loadPKCS12", &[raw, pass])?;
    }
    Ok(())
}

fn configure_client_session(
    context: &mut NativeContext<'_>,
    inner: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    configure_client_cert_engine(context, inner, options)?;
    configure_ticket_keys(context, inner, options)?;
    configure_session_timeout(context, inner, options)
}

fn configure_client_cert_engine(
    context: &mut NativeContext<'_>,
    inner: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let engine = get(context, options, "clientCertEngine")?;
    if context.string_text(engine)?.is_some() {
        if crate::modules::crypto_engine_shared_vm::SUPPORTED {
            call_method(context, inner, "setClientCertEngine", &[engine])?;
        }
    } else if !absent(context, engine) {
        return Err(
            crate::modules::util_shared_vm::argument_type_error_with_expected(
                context,
                engine,
                "options.clientCertEngine",
                "of type string or one of null or undefined",
            )?,
        );
    }
    Ok(())
}

fn configure_ticket_keys(
    context: &mut NativeContext<'_>,
    inner: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let ticket_keys = get(context, options, "ticketKeys")?;
    if absent(context, ticket_keys) {
        return Ok(());
    }
    let Some(bytes) = context.view_bytes_rooted(ticket_keys) else {
        return Err(
            crate::modules::util_shared_vm::argument_type_error_with_expected(
                context,
                ticket_keys,
                "options.ticketKeys",
                "an instance of Buffer, TypedArray, or DataView",
            )?,
        );
    };
    if bytes.len() != TICKET_KEYS_LENGTH {
        let length = context.number(bytes.len() as f64);
        return Err(crate::modules::util_shared_vm::argument_value_error(
            context,
            length,
            "options.ticketKeys",
            "must be exactly 48 bytes",
        )?);
    }
    call_method(context, inner, "setTicketKeys", &[ticket_keys])?;
    Ok(())
}

fn configure_session_timeout(
    context: &mut NativeContext<'_>,
    inner: RootId,
    options: RootId,
) -> Result<(), RootedError> {
    let timeout = get(context, options, "sessionTimeout")?;
    if absent(context, timeout) {
        return Ok(());
    }
    let maximum = context.number(f64::from(i32::MAX));
    crate::modules::util_shared_vm::validate_integer(
        context,
        timeout,
        "options.sessionTimeout",
        0.0,
        maximum,
    )?;
    call_method(context, inner, "setSessionTimeout", &[timeout])?;
    Ok(())
}
