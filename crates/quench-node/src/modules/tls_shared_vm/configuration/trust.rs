//! CA, root, CRL and partial-chain trust settings of a `SecureContext`.
use super::*;
use crate::modules::node_errors_shared_vm::{throw_plain_coded, ErrorClass};
use foreign_types::{ForeignType, ForeignTypeRef};

/// `addCACert`: adds the certificates of the PEM bundle to the context's trust store.
pub(super) fn add_ca_certs(
    context: &mut NativeContext<'_>,
    op: &Operation<'_>,
) -> Result<RootId, RootedError> {
    let bytes = super::super::material_bytes(context, op.value, "options.ca")?;
    let certs = super::super::trusted_certificates_from_pem(&bytes)
        .map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))?;
    for cert in certs {
        let result = op
            .shared
            .borrow_mut()
            .modules
            .tls_contexts
            .configuration(op.index)?
            .cert_store_mut()
            .add_cert(cert);
        result
            .map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))?;
    }
    Ok(context.undefined())
}

/// `addRootCerts`: adds the root certificates to the context's trust store.
pub(super) fn add_root_certs(
    context: &mut NativeContext<'_>,
    op: &Operation<'_>,
) -> Result<RootId, RootedError> {
    let roots = root_certificates(context, op)?;
    for root in roots {
        let result = op
            .shared
            .borrow_mut()
            .modules
            .tls_contexts
            .configuration(op.index)?
            .cert_store_mut()
            .add_cert(root);
        result
            .map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))?;
    }
    Ok(context.undefined())
}

/// The roots `addRootCerts` adds: the process defaults when they are set, else the bundled and extra roots.
fn root_certificates(
    context: &mut NativeContext<'_>,
    op: &Operation<'_>,
) -> Result<Vec<openssl::x509::X509>, RootedError> {
    let defaults = op
        .shared
        .borrow()
        .modules
        .tls_contexts
        .default_ca_certificates
        .clone();
    let roots: Vec<openssl::x509::X509> = if let Some(defaults) = defaults {
        if defaults.is_empty() {
            Vec::new()
        } else {
            let pem = defaults.concat();
            openssl::x509::X509::stack_from_pem(pem.as_bytes()).map_err(|error| {
                crate::modules::crypto_error_shared_vm::decorated(context, error)
            })?
        }
    } else {
        bundled_roots()
            .map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))?
            .iter()
            .chain(EXTRA_ROOTS.get(()))
            .map(|root| root.to_owned())
            .collect()
    };
    Ok(roots)
}

/// `setAllowPartialTrustChain`: accepts a chain whose anchor is a trusted intermediate.
pub(super) fn allow_partial_trust_chain(
    context: &mut NativeContext<'_>,
    op: &Operation<'_>,
) -> Result<RootId, RootedError> {
    let result = op
        .shared
        .borrow_mut()
        .modules
        .tls_contexts
        .configuration(op.index)?
        .cert_store_mut()
        .set_flags(openssl::x509::verify::X509VerifyFlags::PARTIAL_CHAIN);
    result.map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))?;
    Ok(context.undefined())
}

/// `addCRL`: adds a certificate revocation list and enables revocation checks.
pub(super) fn add_crl(
    context: &mut NativeContext<'_>,
    op: &Operation<'_>,
) -> Result<RootId, RootedError> {
    let bytes = super::super::material_bytes(context, op.value, "options.crl")?;
    let crl = openssl::x509::X509Crl::from_pem(&bytes).map_err(|_| {
        throw_plain_coded(
            context,
            ErrorClass::Error,
            crate::modules::codes::CRYPTO_OPERATION_FAILED,
            "Failed to parse CRL",
        )
    })?;
    let result = {
        let mut state = op.shared.borrow_mut();
        let store = state
            .modules
            .tls_contexts
            .configuration(op.index)?
            .cert_store_mut();
        let success = unsafe { X509_STORE_add_crl(store.as_ptr(), crl.as_ptr()) };
        if success == 1 {
            store.set_flags(
                openssl::x509::verify::X509VerifyFlags::CRL_CHECK
                    | openssl::x509::verify::X509VerifyFlags::CRL_CHECK_ALL,
            )
        } else {
            Err(openssl::error::ErrorStack::get())
        }
    };
    result.map_err(|error| crate::modules::crypto_error_shared_vm::decorated(context, error))?;
    Ok(context.undefined())
}
