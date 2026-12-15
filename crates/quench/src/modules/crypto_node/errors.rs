//! The errors the crypto module raises, with Node's codes, classes and messages.

use crate::modules::codes;
use crate::modules::js::{Context, Outcome};
use crate::modules::node_errors_shared_vm as node_errors;
use crate::modules::node_errors_shared_vm::ErrorClass;
use quench_runtime::{RootId, RootedError};

/// A crypto error, by its Node code. `Plain` errors carry no code (the native layer's).
pub(crate) enum CryptoError<'a> {
    /// `ERR_CRYPTO_INVALID_DIGEST`, naming the digest when Node does.
    InvalidDigest(Option<&'a str>),
    /// `ERR_OSSL_EVP_INVALID_DIGEST`.
    InvalidDigestUsed,
    /// `ERR_CRYPTO_INVALID_STATE`, naming the operation when Node does.
    InvalidState(Option<&'a str>),
    /// `ERR_CRYPTO_INVALID_STATE` with the native layer's message.
    InvalidStateMessage(&'a str),
    UnknownCipher,
    InvalidKeyLength,
    /// `ERR_CRYPTO_INVALID_KEYLEN` with the native layer's message.
    InvalidKeyLengthMessage(&'a str),
    /// `ERR_CRYPTO_INVALID_KEYTYPE` with the native layer's message.
    InvalidKeyType(&'a str),
    InvalidIv,
    /// `ERR_CRYPTO_INVALID_AUTH_TAG` with its formatted message.
    InvalidAuthTag(String),
    InvalidMessageLength,
    TimingSafeEqualLength,
    /// `ERR_CRYPTO_INVALID_SCRYPT_PARAMS`, with the native reason when there is one.
    InvalidScryptParams(Option<String>),
    ScryptInvalidParameter,
    InvalidCurve,
    /// `ERR_CRYPTO_ECDH_INVALID_FORMAT`, with the format as given.
    EcdhInvalidFormat(String),
    EcdhInvalidPublicKey,
    /// `ERR_CRYPTO_OPERATION_FAILED` with the native layer's message.
    OperationFailed(&'a str),
    /// `ERR_CRYPTO_INVALID_KEY_OBJECT_TYPE`: the type received, and the one expected.
    InvalidKeyObjectType(&'a str, &'a str),
    /// `ERR_CRYPTO_INCOMPATIBLE_KEY_OPTIONS`: the encoding, and why.
    IncompatibleKeyOptions(&'a str, &'a str),
    /// `ERR_CRYPTO_INCOMPATIBLE_KEY`: what is incompatible, and how.
    IncompatibleKey(&'a str, &'a str),
    InvalidJwk,
    JwkUnsupportedKeyType,
    UnknownDhGroup,
    SignKeyRequired,
    /// `ERR_CRYPTO_ENGINE_UNKNOWN`, naming the engine.
    EngineUnknown(&'a str),
    UnsupportedOperation,
    MissingPassphrase,
    /// `ERR_FEATURE_UNAVAILABLE_ON_PLATFORM`.
    FeatureUnavailable(&'a str),
    /// `ERR_MISSING_OPTION`, naming what is required.
    MissingOption(&'a str),
    /// `ERR_MISSING_ARGS` with its formatted message.
    MissingArgs(&'a str),
    /// `ERR_INVALID_THIS`, naming the expected receiver class.
    InvalidThis(&'a str),
    IllegalConstructor,
    /// `ERR_UNKNOWN_ENCODING`, with the encoding as given.
    UnknownEncoding(String),
    /// `ERR_INVALID_ARG_TYPE` with a message the native layer formats (no received value).
    InvalidArgTypeMessage(String),
    /// `ERR_INCOMPATIBLE_OPTION_PAIR` with its formatted message.
    IncompatibleOptionPair(String),
    /// `ERR_MISSING_OPTION`, `ERR_MISSING_ARGS` and `ERR_INVALID_ARG_VALUE` with WebIDL's messages.
    MissingOptionMessage(String),
    MissingArgsMessage(String),
    InvalidArgValueMessage(String),
    /// A codeless `Error`, as the native layer throws it.
    Plain(&'a str),
    /// A codeless `TypeError`.
    PlainType(&'a str),
}

impl CryptoError<'_> {
    fn code(&self) -> Option<codes::Code> {
        self.cipher_code()
            .or_else(|| self.state_key_code())
            .or_else(|| self.key_code())
            .or_else(|| self.argument_code())
    }

    fn cipher_code(&self) -> Option<codes::Code> {
        match self {
            Self::InvalidDigest(_) => Some(codes::CRYPTO_INVALID_DIGEST),
            Self::InvalidDigestUsed => Some(codes::OSSL_EVP_INVALID_DIGEST),
            Self::UnknownCipher => Some(codes::CRYPTO_UNKNOWN_CIPHER),
            Self::InvalidIv => Some(codes::CRYPTO_INVALID_IV),
            Self::InvalidAuthTag(_) => Some(codes::CRYPTO_INVALID_AUTH_TAG),
            Self::InvalidMessageLength => Some(codes::CRYPTO_INVALID_MESSAGELEN),
            Self::TimingSafeEqualLength => Some(codes::CRYPTO_TIMING_SAFE_EQUAL_LENGTH),
            Self::InvalidScryptParams(_) => Some(codes::CRYPTO_INVALID_SCRYPT_PARAMS),
            Self::ScryptInvalidParameter => Some(codes::CRYPTO_SCRYPT_INVALID_PARAMETER),
            _ => None,
        }
    }

    fn state_key_code(&self) -> Option<codes::Code> {
        match self {
            Self::InvalidState(_) | Self::InvalidStateMessage(_) => Some(codes::CRYPTO_INVALID_STATE),
            Self::InvalidKeyLength | Self::InvalidKeyLengthMessage(_) => {
                Some(codes::CRYPTO_INVALID_KEYLEN)
            }
            Self::InvalidKeyType(_) => Some(codes::CRYPTO_INVALID_KEYTYPE),
            Self::InvalidCurve => Some(codes::CRYPTO_INVALID_CURVE),
            Self::EcdhInvalidFormat(_) => Some(codes::CRYPTO_ECDH_INVALID_FORMAT),
            Self::EcdhInvalidPublicKey => Some(codes::CRYPTO_ECDH_INVALID_PUBLIC_KEY),
            Self::OperationFailed(_) => Some(codes::CRYPTO_OPERATION_FAILED),
            Self::InvalidKeyObjectType(..) => Some(codes::CRYPTO_INVALID_KEY_OBJECT_TYPE),
            Self::IncompatibleKeyOptions(..) => Some(codes::CRYPTO_INCOMPATIBLE_KEY_OPTIONS),
            _ => None,
        }
    }

    fn key_code(&self) -> Option<codes::Code> {
        match self {
            Self::IncompatibleKey(..) => Some(codes::CRYPTO_INCOMPATIBLE_KEY),
            Self::InvalidJwk => Some(codes::CRYPTO_INVALID_JWK),
            Self::JwkUnsupportedKeyType => Some(codes::CRYPTO_JWK_UNSUPPORTED_KEY_TYPE),
            Self::UnknownDhGroup => Some(codes::CRYPTO_UNKNOWN_DH_GROUP),
            Self::SignKeyRequired => Some(codes::CRYPTO_SIGN_KEY_REQUIRED),
            Self::EngineUnknown(_) => Some(codes::CRYPTO_ENGINE_UNKNOWN),
            Self::UnsupportedOperation => Some(codes::CRYPTO_UNSUPPORTED_OPERATION),
            Self::MissingPassphrase => Some(codes::MISSING_PASSPHRASE),
            Self::FeatureUnavailable(_) => Some(codes::FEATURE_UNAVAILABLE_ON_PLATFORM),
            _ => None,
        }
    }

    fn argument_code(&self) -> Option<codes::Code> {
        match self {
            Self::MissingOption(_) | Self::MissingOptionMessage(_) => Some(codes::MISSING_OPTION),
            Self::MissingArgs(_) | Self::MissingArgsMessage(_) => Some(codes::MISSING_ARGS),
            Self::InvalidThis(_) => Some(codes::INVALID_THIS),
            Self::IllegalConstructor => Some(codes::ILLEGAL_CONSTRUCTOR),
            Self::UnknownEncoding(_) => Some(codes::UNKNOWN_ENCODING),
            Self::InvalidArgTypeMessage(_) => Some(codes::INVALID_ARG_TYPE),
            Self::IncompatibleOptionPair(_) => Some(codes::INCOMPATIBLE_OPTION_PAIR),
            Self::InvalidArgValueMessage(_) => Some(codes::INVALID_ARG_VALUE),
            _ => None,
        }
    }

    fn class(&self) -> ErrorClass {
        match self {
            Self::InvalidKeyLength
            | Self::InvalidKeyLengthMessage(_)
            | Self::InvalidKeyType(_)
            | Self::InvalidAuthTag(_)
            | Self::InvalidMessageLength
            | Self::TimingSafeEqualLength
            | Self::InvalidScryptParams(_) => ErrorClass::RangeError,
            Self::InvalidDigestUsed
            | Self::InvalidState(..)
            | Self::InvalidStateMessage(..)
            | Self::UnknownCipher
            | Self::ScryptInvalidParameter
            | Self::EcdhInvalidPublicKey
            | Self::OperationFailed(..)
            | Self::IncompatibleKeyOptions(..)
            | Self::IncompatibleKey(..)
            | Self::JwkUnsupportedKeyType
            | Self::UnknownDhGroup
            | Self::SignKeyRequired
            | Self::EngineUnknown(..)
            | Self::UnsupportedOperation
            | Self::FeatureUnavailable(..)
            | Self::Plain(..) => ErrorClass::Error,
            _ => ErrorClass::TypeError,
        }
    }

    /// The message Node gives the error. Each group covers its own variants, and the groups
    /// together cover every variant.
    fn message(&self) -> String {
        self.cipher_message()
            .or_else(|| self.state_message())
            .or_else(|| self.key_message())
            .or_else(|| self.operation_message())
            .or_else(|| self.argument_message())
            .expect("every crypto error has a group that gives its message")
    }

    fn cipher_message(&self) -> Option<String> {
        Some(match self {
            Self::InvalidDigest(Some(name)) => format!("Invalid digest: {name}"),
            Self::InvalidDigest(None) => "Invalid digest".to_owned(),
            Self::InvalidDigestUsed => "Invalid digest used".to_owned(),
            Self::UnknownCipher => "Unknown cipher".to_owned(),
            Self::InvalidIv => "Invalid initialization vector".to_owned(),
            Self::InvalidAuthTag(message) => message.clone(),
            Self::InvalidMessageLength => "Invalid message length".to_owned(),
            Self::TimingSafeEqualLength => {
                "Input buffers must have the same byte length".to_owned()
            }
            _ => return None,
        })
    }

    fn state_message(&self) -> Option<String> {
        Some(match self {
            Self::InvalidState(Some(operation)) => {
                format!("Invalid state for operation {operation}")
            }
            Self::InvalidState(None) => "Invalid state".to_owned(),
            Self::InvalidStateMessage(message) => (*message).to_owned(),
            Self::InvalidScryptParams(Some(reason)) => format!("Invalid scrypt params: {reason}"),
            Self::InvalidScryptParams(None) => "Invalid scrypt params".to_owned(),
            Self::ScryptInvalidParameter => "Invalid scrypt parameter".to_owned(),
            Self::InvalidCurve => "Invalid EC curve name".to_owned(),
            Self::EcdhInvalidFormat(format) => format!("Invalid ECDH format: {format}"),
            _ => return None,
        })
    }

    fn key_message(&self) -> Option<String> {
        Some(match self {
            Self::InvalidKeyLength => "Invalid key length".to_owned(),
            Self::InvalidKeyLengthMessage(message) => (*message).to_owned(),
            Self::InvalidKeyType(message) => (*message).to_owned(),
            Self::InvalidKeyObjectType(actual, expected) => {
                format!("Invalid key object type {actual}, expected {expected}.")
            }
            Self::IncompatibleKeyOptions(encoding, reason) => {
                format!("The selected key encoding {encoding} {reason}.")
            }
            Self::IncompatibleKey(what, how) => format!("Incompatible {what}: {how}"),
            Self::InvalidJwk => "Invalid JWK data".to_owned(),
            Self::JwkUnsupportedKeyType => "Unsupported JWK Key Type.".to_owned(),
            _ => return None,
        })
    }

    fn operation_message(&self) -> Option<String> {
        Some(match self {
            Self::EcdhInvalidPublicKey => "Public key is not valid for specified curve".to_owned(),
            Self::OperationFailed(message) => (*message).to_owned(),
            Self::UnknownDhGroup => "Unknown DH group".to_owned(),
            Self::SignKeyRequired => "No key provided to sign".to_owned(),
            Self::EngineUnknown(id) => format!("Engine \"{id}\" was not found"),
            Self::UnsupportedOperation => "Unsupported crypto operation".to_owned(),
            Self::MissingPassphrase => "Passphrase required for encrypted key".to_owned(),
            Self::FeatureUnavailable(feature) => {
                format!("{feature} is not available on this platform")
            }
            _ => return None,
        })
    }

    fn argument_message(&self) -> Option<String> {
        Some(match self {
            Self::MissingOption(name) => format!("{name} is required"),
            Self::MissingArgs(message) => (*message).to_owned(),
            Self::InvalidThis(class) => format!("Value of \"this\" must be of type {class}"),
            Self::IllegalConstructor => "Illegal constructor".to_owned(),
            Self::UnknownEncoding(encoding) => format!("Unknown encoding: {encoding}"),
            Self::InvalidArgTypeMessage(message)
            | Self::IncompatibleOptionPair(message)
            | Self::MissingOptionMessage(message)
            | Self::MissingArgsMessage(message)
            | Self::InvalidArgValueMessage(message) => message.clone(),
            Self::Plain(message) | Self::PlainType(message) => (*message).to_owned(),
            _ => return None,
        })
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
