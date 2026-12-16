//! The WebCrypto vocabulary: algorithms, usages, digests, curves and the shape of an
//! algorithm's keys, as data tables with the predicates that read them.

use super::*;

/// The WebCrypto algorithms, by their registered names.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Algorithm {
    RsassaPkcs1,
    RsaPss,
    RsaOaep,
    Ecdsa,
    Ecdh,
    AesCtr,
    AesCbc,
    AesGcm,
    AesKw,
    Hmac,
    Ed25519,
    Ed448,
    X25519,
    X448,
    Pbkdf2,
    Hkdf,
}

pub(super) const ALGORITHMS: [(Algorithm, &str); 16] = [
    (Algorithm::RsassaPkcs1, "RSASSA-PKCS1-v1_5"),
    (Algorithm::RsaPss, "RSA-PSS"),
    (Algorithm::RsaOaep, "RSA-OAEP"),
    (Algorithm::Ecdsa, "ECDSA"),
    (Algorithm::Ecdh, "ECDH"),
    (Algorithm::AesCtr, "AES-CTR"),
    (Algorithm::AesCbc, "AES-CBC"),
    (Algorithm::AesGcm, "AES-GCM"),
    (Algorithm::AesKw, "AES-KW"),
    (Algorithm::Hmac, "HMAC"),
    (Algorithm::Ed25519, "Ed25519"),
    (Algorithm::Ed448, "Ed448"),
    (Algorithm::X25519, "X25519"),
    (Algorithm::X448, "X448"),
    (Algorithm::Pbkdf2, "PBKDF2"),
    (Algorithm::Hkdf, "HKDF"),
];

/// What a key may be used for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Usage {
    Encrypt,
    Decrypt,
    Sign,
    Verify,
    DeriveKey,
    DeriveBits,
    WrapKey,
    UnwrapKey,
}

pub(super) const USAGES: [(Usage, &str); 8] = [
    (Usage::Encrypt, "encrypt"),
    (Usage::Decrypt, "decrypt"),
    (Usage::Sign, "sign"),
    (Usage::Verify, "verify"),
    (Usage::DeriveKey, "deriveKey"),
    (Usage::DeriveBits, "deriveBits"),
    (Usage::WrapKey, "wrapKey"),
    (Usage::UnwrapKey, "unwrapKey"),
];

impl Usage {
    pub(super) fn name(self) -> &'static str {
        USAGES[self as usize].1
    }
}

impl Algorithm {
    /// An OKP algorithm's OpenSSL key type and the name its keys generate under.
    pub(super) fn okp_key(self) -> (openssl::pkey::Id, &'static str) {
        match self {
            Algorithm::Ed25519 => (openssl::pkey::Id::ED25519, "ED25519"),
            Algorithm::Ed448 => (openssl::pkey::Id::ED448, "ED448"),
            Algorithm::X25519 => (openssl::pkey::Id::X25519, "X25519"),
            Algorithm::RsassaPkcs1
            | Algorithm::RsaPss
            | Algorithm::RsaOaep
            | Algorithm::Ecdsa
            | Algorithm::Ecdh
            | Algorithm::AesCtr
            | Algorithm::AesCbc
            | Algorithm::AesGcm
            | Algorithm::AesKw
            | Algorithm::Hmac
            | Algorithm::X448
            | Algorithm::Pbkdf2
            | Algorithm::Hkdf => (openssl::pkey::Id::X448, "X448"),
        }
    }

    pub(super) fn name(self) -> &'static str {
        ALGORITHMS[self as usize].1
    }

    pub(super) fn by_name(name: &str) -> Option<Self> {
        ALGORITHMS
            .iter()
            .find(|(_, known)| known.eq_ignore_ascii_case(name))
            .map(|(algorithm, _)| *algorithm)
    }

    pub(super) fn is_aes(self) -> bool {
        matches!(
            self,
            Self::AesCtr | Self::AesCbc | Self::AesGcm | Self::AesKw
        )
    }

    pub(super) fn is_rsa(self) -> bool {
        matches!(self, Self::RsassaPkcs1 | Self::RsaPss | Self::RsaOaep)
    }

    pub(super) fn is_ec(self) -> bool {
        matches!(self, Self::Ecdsa | Self::Ecdh)
    }

    pub(super) fn is_okp(self) -> bool {
        matches!(
            self,
            Self::Ed25519 | Self::Ed448 | Self::X25519 | Self::X448
        )
    }

    /// The usages a public (or secret) key and a private key of this algorithm may have.
    pub(super) fn usages(self) -> (&'static [Usage], &'static [Usage]) {
        use Usage::*;
        match self {
            Self::RsassaPkcs1 | Self::RsaPss | Self::Ecdsa | Self::Ed25519 | Self::Ed448 => {
                (&[Verify], &[Sign])
            }
            Self::RsaOaep => (&[Encrypt, WrapKey], &[Decrypt, UnwrapKey]),
            Self::Ecdh | Self::X25519 | Self::X448 => (&[], &[DeriveKey, DeriveBits]),
            Self::AesCtr | Self::AesCbc | Self::AesGcm => {
                (&[Encrypt, Decrypt, WrapKey, UnwrapKey], &[])
            }
            Self::AesKw => (&[WrapKey, UnwrapKey], &[]),
            Self::Hmac => (&[Sign, Verify], &[]),
            Self::Pbkdf2 | Self::Hkdf => (&[DeriveKey, DeriveBits], &[]),
        }
    }

    /// The OpenSSL key type of an asymmetric algorithm.
    pub(super) fn key_type(self) -> &'static str {
        match self {
            Self::RsassaPkcs1 | Self::RsaOaep | Self::RsaPss => "rsa",
            Self::Ecdsa | Self::Ecdh => "ec",
            Self::Ed25519 => "ed25519",
            Self::Ed448 => "ed448",
            Self::X25519 => "x25519",
            Self::X448 => "x448",
            Self::AesCtr
            | Self::AesCbc
            | Self::AesGcm
            | Self::AesKw
            | Self::Hmac
            | Self::Pbkdf2
            | Self::Hkdf => "secret",
        }
    }
}

/// The digests WebCrypto names.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Hash {
    Sha1,
    Sha256,
    Sha384,
    Sha512,
}

/// `(hash, WebCrypto name, OpenSSL name, block size in bits)`.
pub(super) const HASHES: [(Hash, &str, &str, u32); 4] = [
    (Hash::Sha1, "SHA-1", "sha1", 512),
    (Hash::Sha256, "SHA-256", "sha256", 512),
    (Hash::Sha384, "SHA-384", "sha384", 1024),
    (Hash::Sha512, "SHA-512", "sha512", 1024),
];

impl Hash {
    pub(super) fn name(self) -> &'static str {
        HASHES[self as usize].1
    }

    pub(super) fn openssl(self) -> &'static str {
        HASHES[self as usize].2
    }

    pub(super) fn block_bits(self) -> u32 {
        HASHES[self as usize].3
    }

    pub(super) fn by_name(name: &str) -> Option<Self> {
        HASHES
            .iter()
            .find(|entry| entry.1.eq_ignore_ascii_case(name))
            .map(|entry| entry.0)
    }

    /// The JWK `alg` suffix (`256` in `HS256`).
    pub(super) fn jwk_suffix(self) -> &'static str {
        match self {
            Self::Sha1 => "1",
            Self::Sha256 => "256",
            Self::Sha384 => "384",
            Self::Sha512 => "512",
        }
    }
}

/// The curves WebCrypto names: `(WebCrypto name, OpenSSL name)`.
pub(super) const CURVES: [(&str, &str); 3] = [
    ("P-256", "prime256v1"),
    ("P-384", "secp384r1"),
    ("P-521", "secp521r1"),
];
/// The AES key sizes in bits.
pub(super) const AES_KEY_BITS: [u32; 3] = [128, 192, 256];
/// AES-GCM's tag lengths in bits, and the default.
pub(super) const GCM_TAG_BITS: [u32; 7] = [32, 64, 96, 104, 112, 120, 128];
pub(super) const GCM_DEFAULT_TAG_BITS: u32 = 128;
pub(super) const AES_BLOCK_BYTES: usize = 16;
/// AES-CTR's counter length bound, in bits.
pub(super) const CTR_MAX_LENGTH_BITS: u32 = 128;

/// A CryptoKey's algorithm, as the native layer needs it.
#[derive(Clone)]
pub(crate) struct KeyAlgorithm {
    pub(super) algorithm: Algorithm,
    pub(super) hash: Option<Hash>,
    pub(super) length: Option<u32>,
    pub(super) curve: Option<&'static str>,
    pub(super) modulus_length: Option<u32>,
    pub(super) public_exponent: Option<Vec<u8>>,
    /// Whether `hash` precedes `length` in the guest projection (an imported HMAC key).
    pub(super) hash_first: bool,
}

impl KeyAlgorithm {
    pub(super) fn new(algorithm: Algorithm) -> Self {
        Self {
            algorithm,
            hash: None,
            length: None,
            curve: None,
            modulus_length: None,
            public_exponent: None,
            hash_first: false,
        }
    }
}

/// A CryptoKey's native state.
pub(crate) struct CryptoKeyState {
    pub(super) key: Arc<Key>,
    pub(super) algorithm: KeyAlgorithm,
    pub(super) extractable: bool,
    pub(super) usages: Vec<Usage>,
}
