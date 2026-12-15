//! Native key errors as thrown JavaScript errors: a provider stack decorates the error, and
//! the other key errors carry Node's error class and code.
use super::*;
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_plain_coded};

pub(super) fn native_error(c: &mut Context<'_>, error: KeyError) -> RootedError {
    match error {
        KeyError::OpenSsl(stack) => crate::modules::crypto_error_shared_vm::decorated(c, stack),
        KeyError::UnsupportedPrivatePkcs1 => decoder_unsupported(c),
        KeyError::InvalidCurve(name) => {
            let message = format!("Invalid EC curve: {name}");
            throw_plain_coded(
                c,
                ErrorClass::TypeError,
                codes::CRYPTO_INVALID_CURVE,
                &message,
            )
        }
        KeyError::UnsupportedJwkCurve(curve) => {
            let message = format!("Unsupported JWK EC curve: {curve}.");
            throw_plain_coded(
                c,
                ErrorClass::Error,
                codes::CRYPTO_JWK_UNSUPPORTED_CURVE,
                &message,
            )
        }
        KeyError::Unsupported(text) => unsupported_error(c, text),
        fixed => fixed_coded_error(c, fixed),
    }
}

/// An option or cipher the provider does not support. Node distinguishes a cipher name that
/// cannot be resolved from incompatible options for a cipher it did resolve. Keep the provider
/// lookup error intact through key serialization.
fn unsupported_error(c: &mut Context<'_>, text: &str) -> RootedError {
    if text == "unknown cipher" {
        throw_plain_coded(
            c,
            ErrorClass::TypeError,
            codes::CRYPTO_UNKNOWN_CIPHER,
            "Unknown cipher",
        )
    } else {
        throw_plain_coded(
            c,
            ErrorClass::TypeError,
            codes::CRYPTO_INCOMPATIBLE_KEY_OPTIONS,
            text,
        )
    }
}

/// The key errors whose message and code are fixed.
fn fixed_coded_error(c: &mut Context<'_>, error: KeyError) -> RootedError {
    let (class, code, message) = match error {
        KeyError::InvalidRawKey => (
            ErrorClass::TypeError,
            codes::INVALID_ARG_VALUE,
            "Invalid key data",
        ),
        KeyError::MissingPassphrase => (
            ErrorClass::TypeError,
            codes::MISSING_PASSPHRASE,
            "Passphrase required for encrypted key",
        ),
        KeyError::UnsupportedJwkKeyType
        | KeyError::UnsupportedJwkAlgorithm
        | KeyError::MissingKeySeed
        | KeyError::InvalidJwk => return jwk_coded_error(c, error),
        KeyError::OpenSsl(_)
        | KeyError::UnsupportedPrivatePkcs1
        | KeyError::InvalidCurve(_)
        | KeyError::UnsupportedJwkCurve(_)
        | KeyError::Unsupported(_) => unreachable!("dispatched by native_error"),
    };
    throw_plain_coded(c, class, code, message)
}

/// The JWK key errors whose message and code are fixed.
fn jwk_coded_error(c: &mut Context<'_>, error: KeyError) -> RootedError {
    let (class, code, message) = match error {
        KeyError::UnsupportedJwkKeyType => (
            ErrorClass::Error,
            codes::CRYPTO_JWK_UNSUPPORTED_KEY_TYPE,
            "Unsupported JWK Key Type.",
        ),
        KeyError::UnsupportedJwkAlgorithm => (
            ErrorClass::Error,
            codes::CRYPTO_INVALID_JWK,
            "Unsupported JWK AKP \"alg\"",
        ),
        KeyError::MissingKeySeed => (
            ErrorClass::Error,
            codes::CRYPTO_OPERATION_FAILED,
            "key does not have an available seed",
        ),
        KeyError::InvalidJwk => (
            ErrorClass::TypeError,
            codes::CRYPTO_INVALID_JWK,
            "Invalid JWK key",
        ),
        _ => unreachable!("dispatched by fixed_coded_error"),
    };
    throw_plain_coded(c, class, code, message)
}

/// The error for OpenSSL's decoder rejecting an unsupported PKCS#1 key.
fn decoder_unsupported(c: &mut Context<'_>) -> RootedError {
    match c.error_rooted("error:1E08010C:DECODER routines::unsupported") {
        Ok(error) => {
            let key = c.string_rooted("library");
            let value = c.string_rooted("DECODER routines");
            let member = Member::Data(Key::Rooted(key), DataValue::Capture(0));
            match install_members(c, error, &[member], Attrs::ENUMERABLE, &[value]) {
                Ok(()) => c.throw(error),
                Err(error) => error,
            }
        }
        Err(error) => error,
    }
}
