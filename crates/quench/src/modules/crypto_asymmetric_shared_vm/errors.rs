//! Native key errors as thrown JavaScript errors: a provider stack decorates the error, and
//! the other key errors carry Node's error class and code.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::*;

pub(super) fn native_error(c: &mut Context<'_>, error: KeyError) -> RootedError {
    match error {
        KeyError::OpenSsl(stack) => crate::modules::crypto_error_shared_vm::decorated(c, stack),
        KeyError::UnsupportedPrivatePkcs1 => decoder_unsupported(c),
        KeyError::InvalidCurve(name) => {
            let message = format!("Invalid EC curve: {name}");
            throw_plain_coded(c, Plain::TypeError, codes::CRYPTO_INVALID_CURVE, &message)
        }
        KeyError::UnsupportedJwkCurve(curve) => {
            let message = format!("Unsupported JWK EC curve: {curve}.");
            throw_plain_coded(
                c,
                Plain::Error,
                codes::CRYPTO_JWK_UNSUPPORTED_CURVE,
                &message,
            )
        }
        // Node distinguishes a cipher name that cannot be resolved from
        // incompatible options for a cipher it did resolve. Keep the provider
        // lookup error intact through key serialization.
        KeyError::Unsupported("unknown cipher") => throw_plain_coded(
            c,
            Plain::TypeError,
            codes::CRYPTO_UNKNOWN_CIPHER,
            "Unknown cipher",
        ),
        KeyError::Unsupported(text) => throw_plain_coded(
            c,
            Plain::TypeError,
            codes::CRYPTO_INCOMPATIBLE_KEY_OPTIONS,
            text,
        ),
        error => {
            let (class, code, message) = fixed_key_error(error);
            throw_plain_coded(c, class, code, message)
        }
    }
}

/// The class, Node code and message of a key error whose message is fixed.
fn fixed_key_error(error: KeyError) -> (Plain, codes::Code, &'static str) {
    match error {
        KeyError::InvalidRawKey => (
            Plain::TypeError,
            codes::INVALID_ARG_VALUE,
            "Invalid key data",
        ),
        KeyError::MissingPassphrase => (
            Plain::TypeError,
            codes::MISSING_PASSPHRASE,
            "Passphrase required for encrypted key",
        ),
        KeyError::UnsupportedJwkKeyType => (
            Plain::Error,
            codes::CRYPTO_JWK_UNSUPPORTED_KEY_TYPE,
            "Unsupported JWK Key Type.",
        ),
        KeyError::UnsupportedJwkAlgorithm => (
            Plain::Error,
            codes::CRYPTO_INVALID_JWK,
            "Unsupported JWK AKP \"alg\"",
        ),
        KeyError::MissingKeySeed => (
            Plain::Error,
            codes::CRYPTO_OPERATION_FAILED,
            "key does not have an available seed",
        ),
        KeyError::InvalidJwk => (
            Plain::TypeError,
            codes::CRYPTO_INVALID_JWK,
            "Invalid JWK key",
        ),
        KeyError::OpenSsl(..)
        | KeyError::Unsupported(..)
        | KeyError::UnsupportedPrivatePkcs1
        | KeyError::InvalidCurve(..)
        | KeyError::UnsupportedJwkCurve(..) => unreachable!("native_error reports the other key errors itself"),
    }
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
