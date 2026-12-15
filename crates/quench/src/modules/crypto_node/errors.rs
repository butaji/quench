//! The errors the crypto module raises, with Node's codes, classes and messages.

use crate::modules::codes;
use crate::modules::js::{Context, Outcome};
use crate::modules::node_errors_shared_vm as node_errors;
use crate::modules::node_errors_shared_vm::ErrorClass;
use quench_runtime::{RootId, RootedError};

/// Declares the error enum and its `code`, `class` and `message` from one row per variant:
/// `Variant(fields) => (code, class, message)`. The fields are the payload, bound by name
/// for the message.
macro_rules! crypto_errors {
    (
        $(#[$enum_attr:meta])*
        $vis:vis enum $name:ident<$lt:lifetime> {
            $(
                $(#[$attr:meta])*
                $variant:ident $(($($field:ident : $ty:ty),*))? => ($code:expr, $class:ident, $message:expr)
            ),* $(,)?
        }
    ) => {
        $(#[$enum_attr])*
        $vis enum $name<$lt> {
            $(
                $(#[$attr])*
                $variant $(($($ty),*))?,
            )*
        }

        impl $name<'_> {
            fn code(&self) -> Option<codes::Code> {
                match self {
                    $(Self::$variant { .. } => $code,)*
                }
            }

            fn class(&self) -> ErrorClass {
                match self {
                    $(Self::$variant { .. } => ErrorClass::$class,)*
                }
            }

            /// The message Node gives the error.
            fn message(&self) -> String {
                match self {
                    $(Self::$variant $(($($field),*))? => $message,)*
                }
            }
        }
    };
}

crypto_errors! {
    /// A crypto error, by its Node code. `Plain` errors carry no code (the native layer's).
    pub(crate) enum CryptoError<'a> {
        /// `ERR_CRYPTO_INVALID_DIGEST`, naming the digest when Node does.
        InvalidDigest(name: Option<&'a str>) => (Some(codes::CRYPTO_INVALID_DIGEST), TypeError, match name {
            Some(name) => format!("Invalid digest: {name}"),
            None => "Invalid digest".to_owned(),
        }),
        /// `ERR_OSSL_EVP_INVALID_DIGEST`.
        InvalidDigestUsed => (Some(codes::OSSL_EVP_INVALID_DIGEST), Error, "Invalid digest used".to_owned()),
        /// `ERR_CRYPTO_INVALID_STATE`, naming the operation when Node does.
        InvalidState(operation: Option<&'a str>) => (Some(codes::CRYPTO_INVALID_STATE), Error, match operation {
            Some(operation) => format!("Invalid state for operation {operation}"),
            None => "Invalid state".to_owned(),
        }),
        /// `ERR_CRYPTO_INVALID_STATE` with the native layer's message.
        InvalidStateMessage(message: &'a str) => (Some(codes::CRYPTO_INVALID_STATE), Error, (*message).to_owned()),
        UnknownCipher => (Some(codes::CRYPTO_UNKNOWN_CIPHER), Error, "Unknown cipher".to_owned()),
        InvalidKeyLength => (Some(codes::CRYPTO_INVALID_KEYLEN), RangeError, "Invalid key length".to_owned()),
        /// `ERR_CRYPTO_INVALID_KEYLEN` with the native layer's message.
        InvalidKeyLengthMessage(message: &'a str) => (Some(codes::CRYPTO_INVALID_KEYLEN), RangeError, (*message).to_owned()),
        /// `ERR_CRYPTO_INVALID_KEYTYPE` with the native layer's message.
        InvalidKeyType(message: &'a str) => (Some(codes::CRYPTO_INVALID_KEYTYPE), RangeError, (*message).to_owned()),
        InvalidIv => (Some(codes::CRYPTO_INVALID_IV), TypeError, "Invalid initialization vector".to_owned()),
        /// `ERR_CRYPTO_INVALID_AUTH_TAG` with its formatted message.
        InvalidAuthTag(message: String) => (Some(codes::CRYPTO_INVALID_AUTH_TAG), RangeError, message.clone()),
        InvalidMessageLength => (Some(codes::CRYPTO_INVALID_MESSAGELEN), RangeError, "Invalid message length".to_owned()),
        TimingSafeEqualLength => (
            Some(codes::CRYPTO_TIMING_SAFE_EQUAL_LENGTH),
            RangeError,
            "Input buffers must have the same byte length".to_owned()
        ),
        /// `ERR_CRYPTO_INVALID_SCRYPT_PARAMS`, with the native reason when there is one.
        InvalidScryptParams(reason: Option<String>) => (Some(codes::CRYPTO_INVALID_SCRYPT_PARAMS), RangeError, match reason {
            Some(reason) => format!("Invalid scrypt params: {reason}"),
            None => "Invalid scrypt params".to_owned(),
        }),
        ScryptInvalidParameter => (Some(codes::CRYPTO_SCRYPT_INVALID_PARAMETER), Error, "Invalid scrypt parameter".to_owned()),
        InvalidCurve => (Some(codes::CRYPTO_INVALID_CURVE), TypeError, "Invalid EC curve name".to_owned()),
        /// `ERR_CRYPTO_ECDH_INVALID_FORMAT`, with the format as given.
        EcdhInvalidFormat(format: String) => (Some(codes::CRYPTO_ECDH_INVALID_FORMAT), TypeError, format!("Invalid ECDH format: {format}")),
        EcdhInvalidPublicKey => (Some(codes::CRYPTO_ECDH_INVALID_PUBLIC_KEY), Error, "Public key is not valid for specified curve".to_owned()),
        /// `ERR_CRYPTO_OPERATION_FAILED` with the native layer's message.
        OperationFailed(message: &'a str) => (Some(codes::CRYPTO_OPERATION_FAILED), Error, (*message).to_owned()),
        /// `ERR_CRYPTO_INVALID_KEY_OBJECT_TYPE`: the type received, and the one expected.
        InvalidKeyObjectType(actual: &'a str, expected: &'a str) => (
            Some(codes::CRYPTO_INVALID_KEY_OBJECT_TYPE),
            TypeError,
            format!("Invalid key object type {actual}, expected {expected}.")
        ),
        /// `ERR_CRYPTO_INCOMPATIBLE_KEY_OPTIONS`: the encoding, and why.
        IncompatibleKeyOptions(encoding: &'a str, reason: &'a str) => (
            Some(codes::CRYPTO_INCOMPATIBLE_KEY_OPTIONS),
            Error,
            format!("The selected key encoding {encoding} {reason}.")
        ),
        /// `ERR_CRYPTO_INCOMPATIBLE_KEY`: what is incompatible, and how.
        IncompatibleKey(what: &'a str, how: &'a str) => (Some(codes::CRYPTO_INCOMPATIBLE_KEY), Error, format!("Incompatible {what}: {how}")),
        InvalidJwk => (Some(codes::CRYPTO_INVALID_JWK), TypeError, "Invalid JWK data".to_owned()),
        JwkUnsupportedKeyType => (Some(codes::CRYPTO_JWK_UNSUPPORTED_KEY_TYPE), Error, "Unsupported JWK Key Type.".to_owned()),
        UnknownDhGroup => (Some(codes::CRYPTO_UNKNOWN_DH_GROUP), Error, "Unknown DH group".to_owned()),
        SignKeyRequired => (Some(codes::CRYPTO_SIGN_KEY_REQUIRED), Error, "No key provided to sign".to_owned()),
        /// `ERR_CRYPTO_ENGINE_UNKNOWN`, naming the engine.
        EngineUnknown(id: &'a str) => (Some(codes::CRYPTO_ENGINE_UNKNOWN), Error, format!("Engine \"{id}\" was not found")),
        UnsupportedOperation => (Some(codes::CRYPTO_UNSUPPORTED_OPERATION), Error, "Unsupported crypto operation".to_owned()),
        MissingPassphrase => (Some(codes::MISSING_PASSPHRASE), TypeError, "Passphrase required for encrypted key".to_owned()),
        /// `ERR_FEATURE_UNAVAILABLE_ON_PLATFORM`.
        FeatureUnavailable(feature: &'a str) => (Some(codes::FEATURE_UNAVAILABLE_ON_PLATFORM), Error, format!("{feature} is not available on this platform")),
        /// `ERR_MISSING_OPTION`, naming what is required.
        MissingOption(name: &'a str) => (Some(codes::MISSING_OPTION), TypeError, format!("{name} is required")),
        /// `ERR_MISSING_ARGS` with its formatted message.
        MissingArgs(message: &'a str) => (Some(codes::MISSING_ARGS), TypeError, (*message).to_owned()),
        /// `ERR_INVALID_THIS`, naming the expected receiver class.
        InvalidThis(class: &'a str) => (Some(codes::INVALID_THIS), TypeError, format!("Value of \"this\" must be of type {class}")),
        IllegalConstructor => (Some(codes::ILLEGAL_CONSTRUCTOR), TypeError, "Illegal constructor".to_owned()),
        /// `ERR_UNKNOWN_ENCODING`, with the encoding as given.
        UnknownEncoding(encoding: String) => (Some(codes::UNKNOWN_ENCODING), TypeError, format!("Unknown encoding: {encoding}")),
        /// `ERR_INVALID_ARG_TYPE` with a message the native layer formats (no received value).
        InvalidArgTypeMessage(message: String) => (Some(codes::INVALID_ARG_TYPE), TypeError, message.clone()),
        /// `ERR_INCOMPATIBLE_OPTION_PAIR` with its formatted message.
        IncompatibleOptionPair(message: String) => (Some(codes::INCOMPATIBLE_OPTION_PAIR), TypeError, message.clone()),
        /// `ERR_MISSING_OPTION`, `ERR_MISSING_ARGS` and `ERR_INVALID_ARG_VALUE` with WebIDL's messages.
        MissingOptionMessage(message: String) => (Some(codes::MISSING_OPTION), TypeError, message.clone()),
        MissingArgsMessage(message: String) => (Some(codes::MISSING_ARGS), TypeError, message.clone()),
        InvalidArgValueMessage(message: String) => (Some(codes::INVALID_ARG_VALUE), TypeError, message.clone()),
        /// A codeless `Error`, as the native layer throws it.
        Plain(message: &'a str) => (None, Error, (*message).to_owned()),
        /// A codeless `TypeError`.
        PlainType(message: &'a str) => (None, TypeError, (*message).to_owned()),
    }
}

/// The error, as Node's `new ERR_*()` makes it (not thrown).
pub(crate) fn create(c: &mut Context<'_>, error: CryptoError<'_>) -> Outcome {
    let message = error.message();
    let class = error.class();
    match error.code() {
        Some(code) => node_errors::build_coded(c, class, code, &message),
        None => class.create(c, &message),
    }
}

pub(crate) fn throw(c: &mut Context<'_>, error: CryptoError<'_>) -> RootedError {
    match create(c, error) {
        Ok(value) => c.throw(value),
        Err(error) => error,
    }
}

pub(crate) use crate::modules::util_shared_vm::{invalid_type, invalid_value};

/// The OpenSSL error queue as Node decorates it (`library`, `reason`, `code`).
pub(crate) fn openssl(c: &mut Context<'_>, stack: openssl::error::ErrorStack) -> RootedError {
    crate::modules::crypto_error_shared_vm::decorated(c, stack)
}

/// An OpenSSL call's failure, thrown as the realm's error (`openssl`).
pub(crate) trait OpenSslResult<T> {
    fn ossl(self, c: &mut Context<'_>) -> Result<T, RootedError>;
}

impl<T> OpenSslResult<T> for Result<T, openssl::error::ErrorStack> {
    fn ossl(self, c: &mut Context<'_>) -> Result<T, RootedError> {
        self.map_err(|stack| openssl(c, stack))
    }
}

/// The value a thrown error carries, for a callback or a rejection.
pub(crate) fn caught(error: RootedError) -> Result<RootId, RootedError> {
    match error {
        RootedError {
            exception: Some(exception),
            ..
        } => Ok(exception),
        error => Err(error),
    }
}

/// A `DOMException` with a WebCrypto name (`NotSupportedError`, `OperationError`, ...).
pub(crate) fn dom(c: &mut Context<'_>, message: &str, name: &str) -> RootedError {
    let message = c.string_rooted(message);
    let name = c.string_rooted(name);
    match crate::modules::dom_exception_shared_vm::create(c, message, name) {
        Ok(value) => c.throw(value),
        Err(error) => error,
    }
}
