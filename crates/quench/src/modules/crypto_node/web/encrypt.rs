//! `encrypt` and `decrypt`: RSA-OAEP, and the AES modes WebCrypto runs over OpenSSL.

use super::*;

/// The AES modes WebCrypto runs, and the raw block mode AES-CTR's wrapping counter needs.
#[derive(Clone, Copy, PartialEq, Eq)]
enum AesMode {
    Ecb,
    Cbc,
    Ctr,
    Gcm,
    Wrap,
}

impl AesMode {
    /// The OpenSSL cipher for a key of `bits`.
    fn cipher(self, bits: u32) -> String {
        match self {
            Self::Ecb => format!("aes-{bits}-ecb"),
            Self::Cbc => format!("aes-{bits}-cbc"),
            Self::Ctr => format!("aes-{bits}-ctr"),
            Self::Gcm => format!("aes-{bits}-gcm"),
            Self::Wrap => format!("id-aes{bits}-wrap"),
        }
    }
}

fn key_bits(key: &[u8]) -> u32 {
    key.len() as u32 * BITS_PER_BYTE
}

/// One whole AES operation in a non-AEAD mode.
fn run_cipher(
    mode: AesMode,
    key: &[u8],
    iv: Option<&[u8]>,
    data: &[u8],
    decrypt: bool,
) -> Result<Vec<u8>, openssl::error::ErrorStack> {
    let cipher = openssl::cipher::Cipher::fetch(None, &mode.cipher(key_bits(key)), None)?;
    let mut context = openssl::cipher_ctx::CipherCtx::new()?;
    if mode == AesMode::Wrap {
        // SAFETY: the context is live; key wrap must be allowed before use.
        unsafe {
            openssl_sys::EVP_CIPHER_CTX_set_flags(
                foreign_types::ForeignTypeRef::as_ptr(&*context),
                openssl_sys::EVP_CIPHER_CTX_FLAG_WRAP_ALLOW,
            )
        };
    }
    if decrypt {
        context.decrypt_init(Some(&cipher), Some(key), iv)?;
    } else {
        context.encrypt_init(Some(&cipher), Some(key), iv)?;
    }
    context.set_padding(mode == AesMode::Cbc);
    let mut output = Vec::new();
    context.cipher_update_vec(data, &mut output)?;
    context.cipher_final_vec(&mut output)?;
    Ok(output)
}

/// An AES-GCM context for `key` and `iv`: the cipher, then the IV length, then the key.
fn gcm_context(
    key: &[u8],
    iv: &[u8],
    decrypt: bool,
) -> Result<openssl::cipher_ctx::CipherCtx, openssl::error::ErrorStack> {
    let cipher = openssl::cipher::Cipher::fetch(None, &AesMode::Gcm.cipher(key_bits(key)), None)?;
    let mut context = openssl::cipher_ctx::CipherCtx::new()?;
    if decrypt {
        context.decrypt_init(Some(&cipher), None, None)?;
    } else {
        context.encrypt_init(Some(&cipher), None, None)?;
    }
    context.set_iv_length(iv.len())?;
    if decrypt {
        context.decrypt_init(None, Some(key), Some(iv))?;
    } else {
        context.encrypt_init(None, Some(key), Some(iv))?;
    }
    Ok(context)
}

/// AES-GCM over `data`: encryption appends the `tag_bytes` tag, decryption checks it.
fn aes_gcm(
    key: &[u8],
    iv: &[u8],
    aad: Option<&[u8]>,
    tag_bytes: usize,
    data: &[u8],
    decrypt: bool,
) -> Result<Vec<u8>, openssl::error::ErrorStack> {
    let mut context = gcm_context(key, iv, decrypt)?;
    if let Some(aad) = aad {
        context.cipher_update(aad, None)?;
    }
    let mut output = Vec::new();
    if decrypt {
        if data.len() < tag_bytes {
            return Err(openssl::error::ErrorStack::get());
        }
        let (body, tag) = data.split_at(data.len() - tag_bytes);
        context.set_tag(tag)?;
        context.cipher_update_vec(body, &mut output)?;
        context.cipher_final_vec(&mut output)?;
    } else {
        context.cipher_update_vec(data, &mut output)?;
        context.cipher_final_vec(&mut output)?;
        let mut tag = vec![0; tag_bytes];
        context.tag(&mut tag)?;
        output.extend(tag);
    }
    Ok(output)
}

/// AES-CTR with a counter of `length` bits: the counter block wraps within those bits.
fn aes_ctr(
    key: &[u8],
    counter: &[u8],
    length: u32,
    data: &[u8],
) -> Result<Vec<u8>, openssl::error::ErrorStack> {
    if length >= CTR_MAX_LENGTH_BITS {
        return run_cipher(AesMode::Ctr, key, Some(counter), data, false);
    }
    // Encrypt block by block so the low `length` bits wrap instead of carrying.
    let mut block = counter.to_vec();
    let mut output = Vec::with_capacity(data.len());
    for chunk in data.chunks(AES_BLOCK_BYTES) {
        let stream = run_cipher(AesMode::Ecb, key, None, &block, false)?;
        output.extend(chunk.iter().zip(stream).map(|(byte, key)| byte ^ key));
        increment_counter(&mut block, length);
    }
    Ok(output)
}

fn increment_counter(block: &mut [u8], length: u32) {
    let mut remaining = length;
    for byte in block.iter_mut().rev() {
        if remaining == 0 {
            break;
        }
        let width = remaining.min(BITS_PER_BYTE);
        let mask = if width == BITS_PER_BYTE {
            u8::MAX
        } else {
            (1u8 << width) - 1
        };
        let next = (*byte & mask).wrapping_add(1) & mask;
        *byte = (*byte & !mask) | next;
        remaining -= width;
        if next != 0 {
            break;
        }
    }
}

/// One encryption or decryption of `data` under the algorithm's mode.
pub(super) fn cipher_operation(
    c: &mut Context<'_>,
    normalized: &Normalized,
    key: &Key,
    algorithm: &KeyAlgorithm,
    data: &[u8],
    decrypt: bool,
) -> Result<Vec<u8>, RootedError> {
    match normalized.algorithm {
        Algorithm::RsaOaep => rsa_oaep_operation(c, normalized, key, algorithm, data, decrypt),
        Algorithm::AesCbc => aes_cbc_operation(c, normalized, key, data, decrypt),
        Algorithm::AesCtr => aes_ctr_operation(c, normalized, key, data),
        Algorithm::AesGcm => aes_gcm_operation(c, normalized, key, data, decrypt),
        Algorithm::AesKw => run_cipher(
            AesMode::Wrap,
            key.secret().unwrap_or_default(),
            None,
            data,
            decrypt,
        )
        .map_err(|_| operation_failed(c)),
        Algorithm::RsassaPkcs1
        | Algorithm::RsaPss
        | Algorithm::Ecdsa
        | Algorithm::Ecdh
        | Algorithm::Hmac
        | Algorithm::Ed25519
        | Algorithm::Ed448
        | Algorithm::X25519
        | Algorithm::X448
        | Algorithm::Pbkdf2
        | Algorithm::Hkdf => Err(unrecognized(c)),
    }
}

fn rsa_oaep_operation(
    c: &mut Context<'_>,
    normalized: &Normalized,
    key: &Key,
    algorithm: &KeyAlgorithm,
    data: &[u8],
    decrypt: bool,
) -> Result<Vec<u8>, RootedError> {
    use crate::modules::crypto_asymmetric_operations::{rsa, RsaOperation, RsaOptions};
    let label = optional_bytes_member(c, normalized, "RsaOaepParams", "label")?;
    let hash = algorithm.hash.unwrap_or(Hash::Sha1);
    let digest = crate::modules::crypto_digest::Digest::fetch(hash.openssl())
        .map_err(|_| operation_failed(c))?;
    let owned = key.asymmetric().ok_or_else(|| operation_failed(c))?;
    let options = RsaOptions {
        padding: openssl::rsa::Padding::PKCS1_OAEP,
        digest: Some(&digest),
        mgf1_digest: Some(&digest),
        label: label.as_deref().filter(|label| !label.is_empty()),
    };
    let operation = if decrypt {
        RsaOperation::PrivateDecrypt
    } else {
        RsaOperation::PublicEncrypt
    };
    rsa(owned, operation, data, &options).map_err(|_| operation_failed(c))
}

fn aes_cbc_operation(
    c: &mut Context<'_>,
    normalized: &Normalized,
    key: &Key,
    data: &[u8],
    decrypt: bool,
) -> Result<Vec<u8>, RootedError> {
    let iv = bytes_member(c, normalized, "AesCbcParams", "iv")?;
    if iv.len() != AES_BLOCK_BYTES {
        return Err(errors::dom(
            c,
            "algorithm.iv must contain exactly 16 bytes",
            "OperationError",
        ));
    }
    run_cipher(
        AesMode::Cbc,
        key.secret().unwrap_or_default(),
        Some(&iv),
        data,
        decrypt,
    )
    .map_err(|_| operation_failed(c))
}

fn aes_ctr_operation(
    c: &mut Context<'_>,
    normalized: &Normalized,
    key: &Key,
    data: &[u8],
) -> Result<Vec<u8>, RootedError> {
    let counter = bytes_member(c, normalized, "AesCtrParams", "counter")?;
    let length = number_member(c, normalized, "AesCtrParams", "length")? as u32;
    if counter.len() != AES_BLOCK_BYTES {
        return Err(errors::dom(
            c,
            "algorithm.counter must contain exactly 16 bytes",
            "OperationError",
        ));
    }
    if length == 0 || length > CTR_MAX_LENGTH_BITS {
        return Err(errors::dom(
            c,
            "AES-CTR algorithm.length must be between 1 and 128",
            "OperationError",
        ));
    }
    aes_ctr(key.secret().unwrap_or_default(), &counter, length, data)
        .map_err(|_| operation_failed(c))
}

fn aes_gcm_operation(
    c: &mut Context<'_>,
    normalized: &Normalized,
    key: &Key,
    data: &[u8],
    decrypt: bool,
) -> Result<Vec<u8>, RootedError> {
    let iv = bytes_member(c, normalized, "AesGcmParams", "iv")?;
    let aad = optional_bytes_member(c, normalized, "AesGcmParams", "additionalData")?;
    let tag_bits = optional_number_member(c, normalized, "tagLength")?
        .map(|bits| bits as u32)
        .unwrap_or(GCM_DEFAULT_TAG_BITS);
    if !GCM_TAG_BITS.contains(&tag_bits) {
        let message = format!("{tag_bits} is not a valid AES-GCM tag length");
        return Err(errors::dom(c, &message, "OperationError"));
    }
    let tag_bytes = (tag_bits / BITS_PER_BYTE) as usize;
    aes_gcm(
        key.secret().unwrap_or_default(),
        &iv,
        aad.as_deref(),
        tag_bytes,
        data,
        decrypt,
    )
    .map_err(|_| operation_failed(c))
}

pub(super) fn encrypt_body(c: &mut Context<'_>, call: Call, args: &[RootId]) -> Outcome {
    cipher_body(c, call, args, false)
}

pub(super) fn decrypt_body(c: &mut Context<'_>, call: Call, args: &[RootId]) -> Outcome {
    cipher_body(c, call, args, true)
}

fn cipher_body(c: &mut Context<'_>, call: Call, args: &[RootId], decrypt: bool) -> Outcome {
    let algorithm_value = arg(c, args, 0);
    let (_, key, algorithm, _, usages) = call.crypto_key(c, args, Arg::Second)?;
    let data = call.buffer_source(c, args, Arg::Third)?;
    let operation = if decrypt {
        Operation::Decrypt
    } else {
        Operation::Encrypt
    };
    let normalized = normalize(c, algorithm_value, operation)?;
    let usage = if decrypt {
        Usage::Decrypt
    } else {
        Usage::Encrypt
    };
    cipher_usable(c, &usages, usage, &normalized, &algorithm)?;
    let output = cipher_operation(c, &normalized, &key, &algorithm, &data, decrypt)?;
    array_buffer(c, output)
}
