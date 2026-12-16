//! The native requests a crypto job holds from its constructor until its worker runs them.
use super::*;

pub(super) struct HashRequest {
    pub(super) digest: std::sync::Arc<super::super::crypto_digest::Digest>,
    pub(super) input: Option<Vec<u8>>,
    pub(super) output_length: Option<usize>,
}
pub(super) struct HmacRequest {
    pub(super) digest: std::sync::Arc<super::super::crypto_digest::Digest>,
    pub(super) key: std::sync::Arc<Material>,
    pub(super) data: Vec<u8>,
    pub(super) signature: Option<Vec<u8>>,
}
pub(super) struct RsaCipherRequest {
    pub(super) key: std::sync::Arc<super::super::crypto_asymmetric::OwnedKey>,
    pub(super) encrypt: bool,
    pub(super) data: Vec<u8>,
    pub(super) digest: std::sync::Arc<super::super::crypto_digest::Digest>,
    pub(super) label: Vec<u8>,
}
pub(super) struct DhBitsRequest {
    pub(super) private_key: std::sync::Arc<super::super::crypto_asymmetric::OwnedKey>,
    pub(super) public_key: std::sync::Arc<super::super::crypto_asymmetric::OwnedKey>,
}
/// A native request: its inputs come from the job record, or it carries them all.
pub(super) enum NativeRequest {
    Recorded(RecordedRequest),
    Plain(PlainRequest),
}
/// A request whose inputs may come from the job record, else its own.
pub(super) enum RecordedRequest {
    Pbkdf2(Pbkdf2Request),
    Sign(super::super::crypto_signature_request::Request),
    Hash(HashRequest),
    Hkdf(HkdfRequest),
}
/// A request that carries all its inputs.
pub(super) enum PlainRequest {
    Random(usize),
    Aes(AesRequest),
    Argon2(Argon2Request),
    Hmac(HmacRequest),
    RsaCipher(RsaCipherRequest),
    DhBits(DhBitsRequest),
    Kmac(super::kmac_request::Request),
    Kem(super::kem_request::Request),
    KeyPair(super::super::crypto_keypair_request::Request),
}
impl From<RecordedRequest> for NativeRequest {
    fn from(request: RecordedRequest) -> Self {
        Self::Recorded(request)
    }
}
impl From<PlainRequest> for NativeRequest {
    fn from(request: PlainRequest) -> Self {
        Self::Plain(request)
    }
}
pub(super) struct AesRequest {
    pub(super) encrypt: bool,
    pub(super) key: std::sync::Arc<Material>,
    pub(super) data: Vec<u8>,
    pub(super) variant: u32,
    pub(super) iv: Vec<u8>,
    pub(super) tag_length: usize,
    pub(super) additional_data: Vec<u8>,
}
pub(super) struct HkdfRequest {
    pub(super) digest: std::sync::Arc<super::super::crypto_digest::Digest>,
    pub(super) key: Option<std::sync::Arc<Material>>,
    pub(super) salt: Option<Vec<u8>>,
    pub(super) info: Option<Vec<u8>>,
    pub(super) length: usize,
}
pub(super) struct Pbkdf2Request {
    pub(super) digest: std::sync::Arc<super::super::crypto_digest::Digest>,
    pub(super) password: Option<std::sync::Arc<Material>>,
    pub(super) salt: Option<Vec<u8>>,
    pub(super) iterations: u32,
    pub(super) length: usize,
}
pub(super) struct Argon2Request {
    pub(super) algorithm: u32,
    pub(super) message: std::sync::Arc<Material>,
    pub(super) nonce: Vec<u8>,
    pub(super) parallelism: u32,
    pub(super) tag_length: usize,
    pub(super) memory: u32,
    pub(super) passes: u32,
    pub(super) secret: Vec<u8>,
    pub(super) associated_data: Vec<u8>,
}
