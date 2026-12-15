//! Node's error codes for OpenSSL verification results, and the verify error they build.
use super::*;
use crate::modules::node_errors_shared_vm::ErrorClass;

/// OpenSSL's X509 verify results with the code names Node reports for them.
const VERIFY_CODES: &[(i32, &str)] = &[
    (
        openssl_sys::X509_V_ERR_UNABLE_TO_GET_ISSUER_CERT,
        "UNABLE_TO_GET_ISSUER_CERT",
    ),
    (
        openssl_sys::X509_V_ERR_UNABLE_TO_GET_CRL,
        "UNABLE_TO_GET_CRL",
    ),
    (
        openssl_sys::X509_V_ERR_UNABLE_TO_DECRYPT_CERT_SIGNATURE,
        "UNABLE_TO_DECRYPT_CERT_SIGNATURE",
    ),
    (
        openssl_sys::X509_V_ERR_UNABLE_TO_DECRYPT_CRL_SIGNATURE,
        "UNABLE_TO_DECRYPT_CRL_SIGNATURE",
    ),
    (
        openssl_sys::X509_V_ERR_UNABLE_TO_DECODE_ISSUER_PUBLIC_KEY,
        "UNABLE_TO_DECODE_ISSUER_PUBLIC_KEY",
    ),
    (
        openssl_sys::X509_V_ERR_CERT_SIGNATURE_FAILURE,
        "CERT_SIGNATURE_FAILURE",
    ),
    (
        openssl_sys::X509_V_ERR_CRL_SIGNATURE_FAILURE,
        "CRL_SIGNATURE_FAILURE",
    ),
    (
        openssl_sys::X509_V_ERR_CERT_NOT_YET_VALID,
        "CERT_NOT_YET_VALID",
    ),
    (openssl_sys::X509_V_ERR_CERT_HAS_EXPIRED, "CERT_HAS_EXPIRED"),
    (
        openssl_sys::X509_V_ERR_CRL_NOT_YET_VALID,
        "CRL_NOT_YET_VALID",
    ),
    (openssl_sys::X509_V_ERR_CRL_HAS_EXPIRED, "CRL_HAS_EXPIRED"),
    (
        openssl_sys::X509_V_ERR_ERROR_IN_CERT_NOT_BEFORE_FIELD,
        "ERROR_IN_CERT_NOT_BEFORE_FIELD",
    ),
    (
        openssl_sys::X509_V_ERR_ERROR_IN_CERT_NOT_AFTER_FIELD,
        "ERROR_IN_CERT_NOT_AFTER_FIELD",
    ),
    (
        openssl_sys::X509_V_ERR_ERROR_IN_CRL_LAST_UPDATE_FIELD,
        "ERROR_IN_CRL_LAST_UPDATE_FIELD",
    ),
    (
        openssl_sys::X509_V_ERR_ERROR_IN_CRL_NEXT_UPDATE_FIELD,
        "ERROR_IN_CRL_NEXT_UPDATE_FIELD",
    ),
    (openssl_sys::X509_V_ERR_OUT_OF_MEM, "OUT_OF_MEM"),
    (
        openssl_sys::X509_V_ERR_DEPTH_ZERO_SELF_SIGNED_CERT,
        "DEPTH_ZERO_SELF_SIGNED_CERT",
    ),
    (
        openssl_sys::X509_V_ERR_SELF_SIGNED_CERT_IN_CHAIN,
        "SELF_SIGNED_CERT_IN_CHAIN",
    ),
    (
        openssl_sys::X509_V_ERR_UNABLE_TO_GET_ISSUER_CERT_LOCALLY,
        "UNABLE_TO_GET_ISSUER_CERT_LOCALLY",
    ),
    (
        openssl_sys::X509_V_ERR_UNABLE_TO_VERIFY_LEAF_SIGNATURE,
        "UNABLE_TO_VERIFY_LEAF_SIGNATURE",
    ),
    (
        openssl_sys::X509_V_ERR_CERT_CHAIN_TOO_LONG,
        "CERT_CHAIN_TOO_LONG",
    ),
    (openssl_sys::X509_V_ERR_CERT_REVOKED, "CERT_REVOKED"),
    (openssl_sys::X509_V_ERR_INVALID_CA, "INVALID_CA"),
    (
        openssl_sys::X509_V_ERR_PATH_LENGTH_EXCEEDED,
        "PATH_LENGTH_EXCEEDED",
    ),
    (openssl_sys::X509_V_ERR_INVALID_PURPOSE, "INVALID_PURPOSE"),
    (openssl_sys::X509_V_ERR_CERT_UNTRUSTED, "CERT_UNTRUSTED"),
    (openssl_sys::X509_V_ERR_CERT_REJECTED, "CERT_REJECTED"),
    (
        openssl_sys::X509_V_ERR_HOSTNAME_MISMATCH,
        "HOSTNAME_MISMATCH",
    ),
];

/// `verify_error` names the verify result, and suggests `--use-system-ca` where Node does.
pub(super) fn verify_error(
    context: &mut NativeContext<'_>,
    result: i32,
    reason: &str,
) -> Result<RootId, RootedError> {
    let code = VERIFY_CODES
        .iter()
        .find(|(known, _)| *known == result)
        .map_or("UNSPECIFIED", |(_, name)| name);

    // Node crypto_common.cc adds this advice for the native chain result.
    let use_system_ca = node_state(context)
        .borrow()
        .exec_argv
        .iter()
        .any(|arg| arg == "--use-system-ca");
    let suggest_system_ca = matches!(
        result,
        openssl_sys::X509_V_ERR_UNABLE_TO_VERIFY_LEAF_SIGNATURE
            | openssl_sys::X509_V_ERR_DEPTH_ZERO_SELF_SIGNED_CERT
    ) || result == openssl_sys::X509_V_ERR_UNABLE_TO_GET_ISSUER_CERT
        && !use_system_ca;
    let reason = if suggest_system_ca {
        format!(
            "{reason}; if the root CA is installed locally, try running Node.js with --use-system-ca"
        )
    } else {
        reason.to_owned()
    };
    let error = plain_text_coded(context, ErrorClass::Error, code, &reason)?;
    Ok(error)
}
