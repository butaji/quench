//! Turns a crypto job's failure into the JavaScript error its callback reports.
use super::*;
#[cfg(quench_openssl_provider)]
use crate::modules::crypto_asymmetric::KeyError;
#[cfg(quench_openssl_provider)]
use crate::modules::crypto_digest::DigestError;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_plain_coded};

/// The message a signature failure reports, by the first OpenSSL reason it carries.
#[cfg(quench_openssl_provider)]
const SIGNATURE_FAILURES: [&str; 6] = [
    "operation not supported for this keytype",
    "digest too big for rsa key",
    "invalid digest",
    "digest not allowed",
    "pss saltlen too small",
    "illegal or unsupported padding mode",
];

pub(super) fn native_error(c: &mut Context<'_>, failure: Failure) -> RootedError {
    match failure {
        #[cfg(quench_openssl_provider)]
        Failure::Sign(error) => sign_error(c, error),
        #[cfg(quench_openssl_provider)]
        Failure::RsaCipher(error) => rsa_cipher_error(c, error),
        #[cfg(quench_openssl_provider)]
        Failure::Hmac(error) => hmac_error(c, error),
        Failure::Crypto(stack) => crate::modules::crypto_error_shared_vm::decorated(c, stack),
        #[cfg(quench_openssl_provider)]
        Failure::Digest(error) => digest_error(c, error),
        #[cfg(quench_openssl_provider)]
        Failure::KeyPair(error) => key_pair_error(c, error),
        #[cfg(quench_openssl_provider)]
        Failure::Kem { decapsulation } => kem_error(c, decapsulation),
        Failure::WorkerDisconnected => thrown_error(c, "Secret key worker disconnected"),
        #[cfg(quench_openssl_provider)]
        fixed => fixed_stack_error(c, fixed),
    }
}

/// A failed OpenSSL derivation or cipher stack, reported under the fixed message its job names.
#[cfg(quench_openssl_provider)]
fn fixed_stack_error(c: &mut Context<'_>, failure: Failure) -> RootedError {
    let (stack, text) = match failure {
        Failure::Pbkdf2(stack) => (stack, "PBKDF2 derivation failed"),
        Failure::Argon2(stack) => (stack, "Argon2 derivation failed"),
        Failure::DhBits(stack) => (stack, "Diffie-Hellman derivation failed"),
        Failure::Cipher(stack) => (stack, "AES cipher operation failed"),
        Failure::Hkdf(stack) => (stack, "HKDF derivation failed"),
        Failure::Derive(stack) => (stack, crate::modules::crypto_node::kdf::DERIVE_FAILED),
        Failure::Kmac(stack) => (stack, "KMAC derivation failed"),
        _ => unreachable!("dispatched by native_error"),
    };
    fixed_failure(c, stack, text)
}

/// An OpenSSL stack reported under one fixed message.
#[cfg(quench_openssl_provider)]
fn fixed_failure(
    c: &mut Context<'_>,
    stack: openssl::error::ErrorStack,
    text: &'static str,
) -> RootedError {
    crate::modules::crypto_error_shared_vm::job_failure(c, &stack, text)
}
#[cfg(quench_openssl_provider)]
fn sign_error(c: &mut Context<'_>, error: KeyError) -> RootedError {
    match error {
        KeyError::OpenSsl(stack) => {
            let text = signature_failure_text(&stack);
            crate::modules::crypto_error_shared_vm::job_failure(c, &stack, text)
        }
        error => key_operation_error(c, error, "Signature job failed"),
    }
}
#[cfg(quench_openssl_provider)]
fn signature_failure_text(stack: &openssl::error::ErrorStack) -> &'static str {
    stack
        .errors()
        .iter()
        .find_map(|error| error.reason())
        .and_then(|reason| {
            SIGNATURE_FAILURES
                .iter()
                .copied()
                .find(|text| text.eq_ignore_ascii_case(reason))
        })
        .unwrap_or("Signature job failed")
}
#[cfg(quench_openssl_provider)]
fn rsa_cipher_error(c: &mut Context<'_>, error: KeyError) -> RootedError {
    match error {
        KeyError::OpenSsl(stack) => {
            crate::modules::crypto_error_shared_vm::job_failure(c, &stack, "RSA cipher job failed")
        }
        error => key_operation_error(c, error, "RSA cipher job failed"),
    }
}
/// A key operation's unsupported-operation message, else the job's fallback message.
#[cfg(quench_openssl_provider)]
fn key_operation_error(
    c: &mut Context<'_>,
    error: KeyError,
    fallback: &'static str,
) -> RootedError {
    let message = match error {
        KeyError::Unsupported(message) => message,
        KeyError::OpenSsl(..)
        | KeyError::InvalidRawKey
        | KeyError::UnsupportedPrivatePkcs1
        | KeyError::InvalidCurve(..)
        | KeyError::UnsupportedJwkCurve(..)
        | KeyError::UnsupportedJwkAlgorithm
        | KeyError::UnsupportedJwkKeyType
        | KeyError::MissingKeySeed
        | KeyError::InvalidJwk
        | KeyError::MissingPassphrase => fallback,
    };
    throw_plain_coded(
        c,
        ErrorClass::Error,
        crate::modules::codes::CRYPTO_OPERATION_FAILED,
        message,
    )
}
#[cfg(quench_openssl_provider)]
fn hmac_error(c: &mut Context<'_>, error: DigestError) -> RootedError {
    match error {
        DigestError::OpenSsl(stack) => {
            crate::modules::crypto_error_shared_vm::job_failure(c, &stack, "HMAC operation failed")
        }
        other => thrown_error(c, &other.to_string()),
    }
}
#[cfg(quench_openssl_provider)]
fn digest_error(c: &mut Context<'_>, error: DigestError) -> RootedError {
    match error {
        DigestError::OpenSsl(stack) => crate::modules::crypto_error_shared_vm::decorated(c, stack),
        other => thrown_error(c, &other.to_string()),
    }
}
#[cfg(quench_openssl_provider)]
fn key_pair_error(c: &mut Context<'_>, error: KeyError) -> RootedError {
    match error {
        KeyError::OpenSsl(stack) if !stack.errors().is_empty() => {
            crate::modules::crypto_error_shared_vm::decorated(c, stack)
        }
        KeyError::Unsupported("unknown cipher") => throw_plain_coded(
            c,
            ErrorClass::Error,
            crate::modules::codes::CRYPTO_UNKNOWN_CIPHER,
            "Unknown cipher",
        ),
        KeyError::OpenSsl(..)
        | KeyError::Unsupported(..)
        | KeyError::InvalidRawKey
        | KeyError::UnsupportedPrivatePkcs1
        | KeyError::InvalidCurve(..)
        | KeyError::UnsupportedJwkCurve(..)
        | KeyError::UnsupportedJwkAlgorithm
        | KeyError::UnsupportedJwkKeyType
        | KeyError::MissingKeySeed
        | KeyError::InvalidJwk
        | KeyError::MissingPassphrase => thrown_error(c, "Key generation job failed"),
    }
}
#[cfg(quench_openssl_provider)]
fn kem_error(c: &mut Context<'_>, decapsulation: bool) -> RootedError {
    let message = if decapsulation {
        "Decapsulation failed"
    } else {
        "Encapsulation failed"
    };
    throw_plain_coded(
        c,
        ErrorClass::Error,
        crate::modules::codes::CRYPTO_OPERATION_FAILED,
        message,
    )
}
/// A host-thrown error carrying `text`, or the host failure raised while making it.
fn thrown_error(c: &mut Context<'_>, text: &str) -> RootedError {
    match c.error_rooted(text) {
        Ok(error) => c.throw(error),
        Err(error) => error,
    }
}
pub(super) fn exception(c: &mut Context<'_>, error: RootedError) -> Result<RootId, RootedError> {
    if let Some(root) = error.exception {
        Ok(root)
    } else {
        c.error_rooted(&error.to_string())
    }
}
