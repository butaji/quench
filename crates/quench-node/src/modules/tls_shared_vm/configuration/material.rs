//! Certificate, private key, PKCS#12 and engine-backed key operations of a `SecureContext`.
use super::*;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_plain_coded};
use foreign_types::ForeignTypeRef;

/// `setClientCertEngine` and `setEngineKey`: selects an engine-backed client certificate or key.
pub(super) fn set_client_cert_engine(
    context: &mut NativeContext<'_>,
    op: &Operation<'_>,
) -> Result<RootId, RootedError> {
    let name = context
        .string_text(op.value)?
        .ok_or_else(|| RootedError::host("Engine binding requires a string"))?;
    let engine = op
        .args
        .get(1)
        .copied()
        .unwrap_or_else(|| context.undefined());
    let engine = if op.action == "setEngineKey" {
        Some(
            context
                .string_text(engine)?
                .ok_or_else(|| RootedError::host("Engine binding requires a string"))?,
        )
    } else {
        None
    };
    let result = {
        let mut state = op.shared.borrow_mut();
        let configuration = state.modules.tls_contexts.configuration(op.index)?;
        if let Some(engine) = engine {
            crate::modules::crypto_engine_shared_vm::set_key(configuration, &name, &engine)
        } else {
            crate::modules::crypto_engine_shared_vm::set_client(configuration, &name)
        }
    };
    result.map_err(|failure| crate::modules::crypto_engine_shared_vm::error(context, failure))?;
    Ok(context.undefined())
}

/// `setCert`: installs the leaf certificate and the chain that follows it.
pub(super) fn set_certificate_chain(
    context: &mut NativeContext<'_>,
    op: &Operation<'_>,
) -> Result<RootId, RootedError> {
    let bytes = super::super::material_bytes(context, op.value, "options.cert")?;
    let chain = openssl::x509::X509::stack_from_pem(&bytes)
        .map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))?;
    let mut chain = chain.into_iter();
    let cert = chain.next().ok_or_else(|| {
        throw_plain_coded(
            context,
            ErrorClass::Error,
            crate::modules::codes::CRYPTO_OPERATION_FAILED,
            "Failed to parse certificate",
        )
    })?;
    let result = {
        let mut state = op.shared.borrow_mut();
        let configuration = state.modules.tls_contexts.configuration(op.index)?;
        (|| {
            configuration.set_certificate(&cert)?;
            for cert in chain {
                configuration.add_extra_chain_cert(cert)?;
            }
            Ok::<_, openssl::error::ErrorStack>(())
        })()
    };
    result.map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))?;
    Ok(context.undefined())
}

/// `setKey`: installs the private key, decrypting it with the optional passphrase.
pub(super) fn set_private_key(
    context: &mut NativeContext<'_>,
    op: &Operation<'_>,
) -> Result<RootId, RootedError> {
    let bytes = super::super::material_bytes(context, op.value, "options.key")?;
    let pass = op
        .args
        .get(1)
        .copied()
        .unwrap_or_else(|| context.undefined());
    let key = if absent(context, pass) {
        openssl::pkey::PKey::private_key_from_pem(&bytes)
    } else {
        let password = context
            .string_text(pass)?
            .ok_or_else(|| RootedError::host("TLS key passphrase requires a string"))?;
        openssl::pkey::PKey::private_key_from_pem_passphrase(&bytes, password.as_bytes())
    }
    .map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))?;
    let result = op
        .shared
        .borrow_mut()
        .modules
        .tls_contexts
        .configuration(op.index)?
        .set_private_key(&key);
    result.map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))?;
    Ok(context.undefined())
}

/// `loadPKCS12`: installs the certificate, key and CA chain of a PKCS#12 archive.
pub(super) fn load_pkcs12(
    context: &mut NativeContext<'_>,
    op: &Operation<'_>,
) -> Result<RootId, RootedError> {
    let pass = op
        .args
        .get(1)
        .copied()
        .unwrap_or_else(|| context.undefined());
    let parsed = super::super::parsed_pfx(context, op.value, pass)?;
    let result = {
        let mut state = op.shared.borrow_mut();
        let configuration = state.modules.tls_contexts.configuration(op.index)?;
        (|| {
            configuration.set_certificate(parsed.cert.as_ref().expect("validated certificate"))?;
            configuration.set_private_key(parsed.pkey.as_ref().expect("validated key"))?;
            if let Some(ca) = parsed.ca {
                for cert in ca {
                    configuration.add_extra_chain_cert(cert.clone())?;
                    configuration.add_client_ca(&cert)?;
                    // Node ignores duplicate-store insertion errors.
                    let _ = configuration.cert_store_mut().add_cert(cert);
                }
            }
            Ok::<_, openssl::error::ErrorStack>(())
        })()
    };
    result.map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))?;
    Ok(context.undefined())
}

/// `getCertificate`: the DER bytes of the context's current leaf certificate, or `null`.
pub(super) fn get_certificate(
    context: &mut NativeContext<'_>,
    op: &Operation<'_>,
) -> Result<RootId, RootedError> {
    let bytes = {
        let mut state = op.shared.borrow_mut();
        let configuration = state.modules.tls_contexts.configuration(op.index)?;
        let cert = unsafe { openssl_sys::SSL_CTX_get0_certificate(configuration.as_ptr()) };
        if cert.is_null() {
            None
        } else {
            // SSL_CTX retains this X509 while the configuration borrow is held.
            Some(unsafe { openssl::x509::X509Ref::from_ptr(cert) }.to_der())
        }
    };
    let Some(bytes) = bytes else {
        return Ok(context.null());
    };
    let bytes =
        bytes.map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))?;
    crate::modules::buffer_shared_vm::from_bytes(context, &bytes)
}
