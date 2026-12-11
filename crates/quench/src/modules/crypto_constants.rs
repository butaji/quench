//! Native ABI constants shared by the public and internal crypto namespaces.
//! Padding values come from the linked OpenSSL headers; the salt/check flags
//! below are the literal ABI definitions in openssl/rsa.h and openssl/dh.h.
use crate::modules::js::node_state;
use quench_runtime::{NativeContext, RootId, RootedError};
// node_constants.cc retains this historical ABI when OpenSSL removes its macro.
const RSA_SSLV23_PADDING: i32 = 2;
const CACHE: &str = "\0binding:crypto/constants";
#[repr(i32)]
enum SaltLength {
    Digest = -1,
    Auto = -2,
}
#[repr(u32)]
enum DhCheck {
    NotPrime = 1,
    NotSafePrime = 2,
    UnableToCheckGenerator = 4,
    NotSuitableGenerator = 8,
}
/// `SSL_OP_*` option bits, from OpenSSL 3's openssl/ssl.h (the bits Node reports).
mod ssl_op {
    pub(super) const LEGACY_SERVER_CONNECT: u64 = 1 << 2;
    pub(super) const ALLOW_NO_DHE_KEX: u64 = 1 << 10;
    pub(super) const DONT_INSERT_EMPTY_FRAGMENTS: u64 = 1 << 11;
    pub(super) const NO_QUERY_MTU: u64 = 1 << 12;
    pub(super) const COOKIE_EXCHANGE: u64 = 1 << 13;
    pub(super) const NO_TICKET: u64 = 1 << 14;
    pub(super) const CISCO_ANYCONNECT: u64 = 1 << 15;
    pub(super) const NO_SESSION_RESUMPTION_ON_RENEGOTIATION: u64 = 1 << 16;
    pub(super) const NO_COMPRESSION: u64 = 1 << 17;
    pub(super) const ALLOW_UNSAFE_LEGACY_RENEGOTIATION: u64 = 1 << 18;
    pub(super) const NO_ENCRYPT_THEN_MAC: u64 = 1 << 19;
    pub(super) const PRIORITIZE_CHACHA: u64 = 1 << 21;
    pub(super) const CIPHER_SERVER_PREFERENCE: u64 = 1 << 22;
    pub(super) const TLS_ROLLBACK_BUG: u64 = 1 << 23;
    pub(super) const NO_SSLV3: u64 = 1 << 25;
    pub(super) const NO_TLSV1: u64 = 1 << 26;
    pub(super) const NO_TLSV1_2: u64 = 1 << 27;
    pub(super) const NO_TLSV1_1: u64 = 1 << 28;
    pub(super) const NO_TLSV1_3: u64 = 1 << 29;
    pub(super) const NO_RENEGOTIATION: u64 = 1 << 30;
    pub(super) const CRYPTOPRO_TLSEXT_BUG: u64 = 1 << 31;
    /// SSLv2 support was removed; the option is kept as no bits.
    pub(super) const NO_SSLV2: u64 = 0;
    /// `SSL_OP_ALL`: the bug workarounds OpenSSL enables together.
    pub(super) const ALL: u64 = CRYPTOPRO_TLSEXT_BUG
        | DONT_INSERT_EMPTY_FRAGMENTS
        | TLSEXT_PADDING
        | SAFARI_ECDHE_ECDSA_BUG;
    const TLSEXT_PADDING: u64 = 1 << 4;
    const SAFARI_ECDHE_ECDSA_BUG: u64 = 1 << 6;
}
/// `ENGINE_METHOD_*` selection bits, from openssl/engine.h.
mod engine_method {
    pub(super) const RSA: u32 = 0x1;
    pub(super) const DSA: u32 = 0x2;
    pub(super) const DH: u32 = 0x4;
    pub(super) const RAND: u32 = 0x8;
    pub(super) const CIPHERS: u32 = 0x40;
    pub(super) const DIGESTS: u32 = 0x80;
    pub(super) const PKEY_METHS: u32 = 0x200;
    pub(super) const PKEY_ASN1_METHS: u32 = 0x400;
    pub(super) const EC: u32 = 0x800;
    pub(super) const NONE: u32 = 0;
}
/// `point_conversion_form_t`, from openssl/ec.h.
#[repr(u32)]
enum PointConversion {
    Compressed = 2,
    Uncompressed = 4,
    Hybrid = 6,
}
/// A crypto constant's value: a number, Node's default cipher list, or the loaded OpenSSL's
/// version number.
enum Constant {
    Number(f64),
    Text(&'static str),
    /// Read from the loaded library's version text (`process_state::openssl_version`), so a
    /// static image that links no OpenSSL still answers `constants.crypto`.
    OpenSslVersion,
}

/// The bit positions of the major, minor and patch fields of `OPENSSL_VERSION_NUMBER`.
const MAJOR_SHIFT: u32 = 28;
const MINOR_SHIFT: u32 = 20;
const PATCH_SHIFT: u32 = 12;
/// The major release assumed when the version text names none.
const FALLBACK_OPENSSL_MAJOR: u64 = 3;

/// Node's `OPENSSL_VERSION_NUMBER` for the loaded (or fallback) release: major << 28,
/// minor << 20, patch << 12.
fn openssl_version_number() -> u64 {
    let release = crate::modules::process_state::openssl_version();
    let mut parts = release
        .split('.')
        .map(|part| part.parse::<u64>().unwrap_or(0));
    let (major, minor, patch) = (
        parts.next().unwrap_or(FALLBACK_OPENSSL_MAJOR),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    );
    (major << MAJOR_SHIFT) | (minor << MINOR_SHIFT) | (patch << PATCH_SHIFT)
}

/// The numeric and text constants in node_constants.cc's DefineCryptoConstants order, which
/// is the order the binding's properties are defined in.
const CONSTANTS: &[(&str, Constant)] = &[
    ("OPENSSL_VERSION_NUMBER", Constant::OpenSslVersion),
    ("SSL_OP_ALL", Constant::Number(ssl_op::ALL as f64)),
    (
        "SSL_OP_ALLOW_NO_DHE_KEX",
        Constant::Number(ssl_op::ALLOW_NO_DHE_KEX as f64),
    ),
    (
        "SSL_OP_ALLOW_UNSAFE_LEGACY_RENEGOTIATION",
        Constant::Number(ssl_op::ALLOW_UNSAFE_LEGACY_RENEGOTIATION as f64),
    ),
    (
        "SSL_OP_CIPHER_SERVER_PREFERENCE",
        Constant::Number(ssl_op::CIPHER_SERVER_PREFERENCE as f64),
    ),
    (
        "SSL_OP_CISCO_ANYCONNECT",
        Constant::Number(ssl_op::CISCO_ANYCONNECT as f64),
    ),
    (
        "SSL_OP_COOKIE_EXCHANGE",
        Constant::Number(ssl_op::COOKIE_EXCHANGE as f64),
    ),
    (
        "SSL_OP_CRYPTOPRO_TLSEXT_BUG",
        Constant::Number(ssl_op::CRYPTOPRO_TLSEXT_BUG as f64),
    ),
    (
        "SSL_OP_DONT_INSERT_EMPTY_FRAGMENTS",
        Constant::Number(ssl_op::DONT_INSERT_EMPTY_FRAGMENTS as f64),
    ),
    (
        "SSL_OP_LEGACY_SERVER_CONNECT",
        Constant::Number(ssl_op::LEGACY_SERVER_CONNECT as f64),
    ),
    (
        "SSL_OP_NO_COMPRESSION",
        Constant::Number(ssl_op::NO_COMPRESSION as f64),
    ),
    (
        "SSL_OP_NO_ENCRYPT_THEN_MAC",
        Constant::Number(ssl_op::NO_ENCRYPT_THEN_MAC as f64),
    ),
    (
        "SSL_OP_NO_QUERY_MTU",
        Constant::Number(ssl_op::NO_QUERY_MTU as f64),
    ),
    (
        "SSL_OP_NO_RENEGOTIATION",
        Constant::Number(ssl_op::NO_RENEGOTIATION as f64),
    ),
    (
        "SSL_OP_NO_SESSION_RESUMPTION_ON_RENEGOTIATION",
        Constant::Number(ssl_op::NO_SESSION_RESUMPTION_ON_RENEGOTIATION as f64),
    ),
    ("SSL_OP_NO_SSLv2", Constant::Number(ssl_op::NO_SSLV2 as f64)),
    ("SSL_OP_NO_SSLv3", Constant::Number(ssl_op::NO_SSLV3 as f64)),
    (
        "SSL_OP_NO_TICKET",
        Constant::Number(ssl_op::NO_TICKET as f64),
    ),
    ("SSL_OP_NO_TLSv1", Constant::Number(ssl_op::NO_TLSV1 as f64)),
    (
        "SSL_OP_NO_TLSv1_1",
        Constant::Number(ssl_op::NO_TLSV1_1 as f64),
    ),
    (
        "SSL_OP_NO_TLSv1_2",
        Constant::Number(ssl_op::NO_TLSV1_2 as f64),
    ),
    (
        "SSL_OP_NO_TLSv1_3",
        Constant::Number(ssl_op::NO_TLSV1_3 as f64),
    ),
    (
        "SSL_OP_PRIORITIZE_CHACHA",
        Constant::Number(ssl_op::PRIORITIZE_CHACHA as f64),
    ),
    (
        "SSL_OP_TLS_ROLLBACK_BUG",
        Constant::Number(ssl_op::TLS_ROLLBACK_BUG as f64),
    ),
    (
        "ENGINE_METHOD_RSA",
        Constant::Number(engine_method::RSA as f64),
    ),
    (
        "ENGINE_METHOD_DSA",
        Constant::Number(engine_method::DSA as f64),
    ),
    (
        "ENGINE_METHOD_DH",
        Constant::Number(engine_method::DH as f64),
    ),
    (
        "ENGINE_METHOD_RAND",
        Constant::Number(engine_method::RAND as f64),
    ),
    (
        "ENGINE_METHOD_EC",
        Constant::Number(engine_method::EC as f64),
    ),
    (
        "ENGINE_METHOD_CIPHERS",
        Constant::Number(engine_method::CIPHERS as f64),
    ),
    (
        "ENGINE_METHOD_DIGESTS",
        Constant::Number(engine_method::DIGESTS as f64),
    ),
    (
        "ENGINE_METHOD_PKEY_METHS",
        Constant::Number(engine_method::PKEY_METHS as f64),
    ),
    (
        "ENGINE_METHOD_PKEY_ASN1_METHS",
        Constant::Number(engine_method::PKEY_ASN1_METHS as f64),
    ),
    (
        "ENGINE_METHOD_ALL",
        Constant::Number(super::crypto_engine_shared_vm::ENGINE_METHOD_ALL as f64),
    ),
    (
        "ENGINE_METHOD_NONE",
        Constant::Number(engine_method::NONE as f64),
    ),
    (
        "DH_CHECK_P_NOT_SAFE_PRIME",
        Constant::Number(DhCheck::NotSafePrime as u32 as f64),
    ),
    (
        "DH_CHECK_P_NOT_PRIME",
        Constant::Number(DhCheck::NotPrime as u32 as f64),
    ),
    (
        "DH_UNABLE_TO_CHECK_GENERATOR",
        Constant::Number(DhCheck::UnableToCheckGenerator as u32 as f64),
    ),
    (
        "DH_NOT_SUITABLE_GENERATOR",
        Constant::Number(DhCheck::NotSuitableGenerator as u32 as f64),
    ),
    (
        "RSA_PKCS1_PADDING",
        Constant::Number(openssl_sys::RSA_PKCS1_PADDING as f64),
    ),
    (
        "RSA_SSLV23_PADDING",
        Constant::Number(RSA_SSLV23_PADDING as f64),
    ),
    (
        "RSA_NO_PADDING",
        Constant::Number(openssl_sys::RSA_NO_PADDING as f64),
    ),
    (
        "RSA_PKCS1_OAEP_PADDING",
        Constant::Number(openssl_sys::RSA_PKCS1_OAEP_PADDING as f64),
    ),
    (
        "RSA_X931_PADDING",
        Constant::Number(openssl_sys::RSA_X931_PADDING as f64),
    ),
    (
        "RSA_PKCS1_PSS_PADDING",
        Constant::Number(openssl_sys::RSA_PKCS1_PSS_PADDING as f64),
    ),
    (
        "RSA_PSS_SALTLEN_DIGEST",
        Constant::Number(SaltLength::Digest as i32 as f64),
    ),
    (
        "RSA_PSS_SALTLEN_MAX_SIGN",
        Constant::Number(SaltLength::Auto as i32 as f64),
    ),
    (
        "RSA_PSS_SALTLEN_AUTO",
        Constant::Number(SaltLength::Auto as i32 as f64),
    ),
    (
        "defaultCoreCipherList",
        Constant::Text(super::tls_shared_vm::DEFAULT_CIPHER_LIST),
    ),
    (
        "TLS1_VERSION",
        Constant::Number(openssl_sys::TLS1_VERSION as f64),
    ),
    (
        "TLS1_1_VERSION",
        Constant::Number(openssl_sys::TLS1_1_VERSION as f64),
    ),
    (
        "TLS1_2_VERSION",
        Constant::Number(openssl_sys::TLS1_2_VERSION as f64),
    ),
    (
        "TLS1_3_VERSION",
        Constant::Number(openssl_sys::TLS1_3_VERSION as f64),
    ),
    (
        "POINT_CONVERSION_COMPRESSED",
        Constant::Number(PointConversion::Compressed as u32 as f64),
    ),
    (
        "POINT_CONVERSION_UNCOMPRESSED",
        Constant::Number(PointConversion::Uncompressed as u32 as f64),
    ),
    (
        "POINT_CONVERSION_HYBRID",
        Constant::Number(PointConversion::Hybrid as u32 as f64),
    ),
];

pub(crate) fn binding(c: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let shared = node_state(c);
    if let Some(root) = shared.borrow().apis.builtin_cache.get(CACHE).copied() {
        return Ok(root);
    }
    let object = c.null_object_rooted()?;
    for (name, value) in CONSTANTS {
        let property = c.string_rooted(name);
        let value = match value {
            Constant::Number(value) => c.number(*value),
            Constant::Text(text) => c.string_rooted(text),
            Constant::OpenSslVersion => c.number(openssl_version_number() as f64),
        };
        c.define_data_property_rooted(object, property, value, false, true, false)?;
    }
    let cli_options = shared.borrow().config.cli.clone();
    let cipher_list = cli_options
        .string_value("--tls-cipher-list")
        .filter(|value| !value.is_empty())
        .unwrap_or(super::tls_shared_vm::DEFAULT_CIPHER_LIST);
    define_cipher_lists(c, object, cipher_list)?;
    let root = c.retain(object)?;
    shared
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(CACHE.into(), root);
    Ok(object)
}

/// The two cipher lists `crypto` reads: `defaultCipherList` (the command line's, or Node's
/// default) and Node's core default.
fn define_cipher_lists(
    c: &mut NativeContext<'_>,
    object: RootId,
    cipher_list: &str,
) -> Result<(), RootedError> {
    for (name, value) in [
        ("defaultCipherList", cipher_list),
        (
            "defaultCoreCipherList",
            super::tls_shared_vm::DEFAULT_CIPHER_LIST,
        ),
    ] {
        let property = c.string_rooted(name);
        let value = c.string_rooted(value);
        // `crypto` replaces `defaultCipherList` with Node's lazy accessor (`lib/crypto.js`),
        // which reads this value, so it stays configurable.
        let configurable = name == "defaultCipherList";
        c.define_data_property_rooted(object, property, value, false, true, configurable)?;
    }
    Ok(())
}
