//! AES and ChaCha20-Poly1305 cipher jobs: the constructors and the OpenSSL cipher work.
use super::requests::AesRequest;
use super::*;
use openssl::symm::{Cipher, Crypter, Mode};
use std::ops::RangeInclusive;

/// The AES block size in bytes.
const AES_BLOCK: usize = 16;
/// The authentication tag length of an AEAD cipher job that names none, and ChaCha20-Poly1305's.
const AEAD_TAG_BYTES: usize = 16;
/// The JavaScript key variant of ChaCha20-Poly1305 (`kKeyVariantChaCha20Poly1305`).
const CHACHA20_POLY1305_VARIANT: u32 = 15;
/// The CBC key variants, whose initialization vector is one block.
const CBC_VARIANTS: RangeInclusive<u32> = 3..=5;
/// The AES key-wrap (KW) variants, which wrap keys rather than stream or block data.
const KEY_WRAP_VARIANTS: RangeInclusive<u32> = 9..=11;
/// The OpenSSL cipher of each AES variant that is not key wrap, and whether it authenticates.
const AES_CIPHERS: [(u32, fn() -> Cipher, bool); 13] = [
    (0, Cipher::aes_128_ctr, false),
    (1, Cipher::aes_192_ctr, false),
    (2, Cipher::aes_256_ctr, false),
    (3, Cipher::aes_128_cbc, false),
    (4, Cipher::aes_192_cbc, false),
    (5, Cipher::aes_256_cbc, false),
    (6, Cipher::aes_128_gcm, true),
    (7, Cipher::aes_192_gcm, true),
    (8, Cipher::aes_256_gcm, true),
    (12, Cipher::aes_128_ocb, true),
    (13, Cipher::aes_192_ocb, true),
    (14, Cipher::aes_256_ocb, true),
    (CHACHA20_POLY1305_VARIANT, Cipher::chacha20_poly1305, true),
];
/// The OpenSSL cipher of each key-wrap variant. Any other variant wraps with AES-256.
const KEY_WRAP_CIPHERS: [(u32, fn() -> Cipher); 2] =
    [(9, Cipher::aes_128_ecb), (10, Cipher::aes_192_ecb)];
/// The 64-bit half-block that RFC 3394 key wrap works on, in bytes.
const WRAP_HALF: usize = 8;
/// RFC 3394's initial value, which each unwrapped half must equal.
const WRAP_IV: u8 = 0xa6;
/// RFC 3394's number of wrapping rounds.
const WRAP_STEPS: u64 = 6;
/// The fewest half-blocks a key wrap carries.
const WRAP_MIN_HALVES: usize = 2;
/// The output one update may produce past its input: a block of slack.
const CRYPTER_SCRATCH: usize = 2 * AES_BLOCK;
type Half = [u8; WRAP_HALF];

pub(crate) fn create_aes(
    c: &mut Context<'_>,
    job: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = c.undefined();
    let [mode_arg]: [RootId; 1] = arguments(args, missing);
    let request = aes_request(c, args)?;
    register(
        c,
        job,
        &[("mode", mode_arg)],
        "AES_CIPHERJOB",
        Some(PlainRequest::Aes(request).into()),
    )
}
/// The validated AES job: its direction, key, data and cipher parameters.
/// The validated AES job: its direction, key, data and cipher parameters.
/// The validated AES job: its direction, key, data and cipher parameters.
fn aes_request(c: &mut Context<'_>, args: &[RootId]) -> Result<AesRequest, RootedError> {
    let missing = c.undefined();
    let [
        mode_arg,
        cipher_arg,
        key_arg,
        data_arg,
        variant_arg,
        iv_arg,
        tag_arg,
        aad_arg,
    ]: [RootId; 8] = arguments(args, missing);
    let encrypt = cipher_direction(c, mode_arg, cipher_arg, "AES")?;
    let key = super::super::crypto_key_material_shared_vm::secret(c, key_arg)?
        .ok_or_else(|| fail(c, "Invalid AES CryptoKey handle"))?;
    let data = c
        .bytes_prefix_rooted(data_arg, usize::MAX)
        .ok_or_else(|| fail(c, "AES input must be a byte source"))?;
    let variant = uint(c, variant_arg)?;
    let iv = aes_iv(c, variant, iv_arg)?;
    let tag_length = authentication_tag_length(c, tag_arg);
    let additional_data = c
        .bytes_prefix_rooted(aad_arg, usize::MAX)
        .unwrap_or_default();
    Ok(AesRequest {
        encrypt,
        key,
        data,
        variant,
        iv,
        tag_length,
        additional_data,
    })
}
/// The initialization vector an AES job names. AES-CBC jobs reject invalid IV sizes when the
/// job is constructed: keep this synchronous check, because deferring it to OpenSSL changes
/// the public CryptoJob contract and causes jobPromise() to observe a different path.
fn aes_iv(c: &mut Context<'_>, variant: u32, arg: RootId) -> Result<Vec<u8>, RootedError> {
    let iv = c.bytes_prefix_rooted(arg, usize::MAX).unwrap_or_default();
    if CBC_VARIANTS.contains(&variant) && iv.len() != AES_BLOCK {
        return Err(fail(c, "Invalid initialization vector"));
    }
    Ok(iv)
}
/// The authentication tag length a cipher job names, else the AEAD default.
fn authentication_tag_length(c: &mut Context<'_>, tag: RootId) -> usize {
    c.rooted_value(tag)
        .and_then(quench_runtime::Value::as_number)
        .filter(|length| length.is_finite() && *length >= 0.0 && length.fract() == 0.0)
        .map(|length| length as usize)
        .unwrap_or(AEAD_TAG_BYTES)
}
pub(crate) fn create_chacha(
    c: &mut Context<'_>,
    job: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = c.undefined();
    let [mode_arg]: [RootId; 1] = arguments(args, missing);
    let request = chacha_request(c, args)?;
    register(
        c,
        job,
        &[("mode", mode_arg)],
        "CHACHA20_POLY1305_CIPHERJOB",
        Some(PlainRequest::Aes(request).into()),
    )
}
/// The validated ChaCha20-Poly1305 job: its direction, key, data, nonce and associated data.
/// The validated ChaCha20-Poly1305 job: its direction, key, data, nonce and associated data.
fn chacha_request(c: &mut Context<'_>, args: &[RootId]) -> Result<AesRequest, RootedError> {
    let missing = c.undefined();
    let [mode_arg, cipher_arg, key_arg, data_arg, iv_arg, aad_arg]: [RootId; 6] =
        arguments(args, missing);
    let encrypt = cipher_direction(c, mode_arg, cipher_arg, "ChaCha20-Poly1305")?;
    let key = super::super::crypto_key_material_shared_vm::secret(c, key_arg)?
        .ok_or_else(|| fail(c, "Invalid ChaCha20-Poly1305 CryptoKey handle"))?;
    let data = c
        .bytes_prefix_rooted(data_arg, usize::MAX)
        .ok_or_else(|| fail(c, "ChaCha20-Poly1305 input must be a byte source"))?;
    let iv = c
        .bytes_prefix_rooted(iv_arg, usize::MAX)
        .unwrap_or_default();
    let additional_data = c
        .bytes_prefix_rooted(aad_arg, usize::MAX)
        .unwrap_or_default();
    Ok(AesRequest {
        encrypt,
        key,
        data,
        variant: CHACHA20_POLY1305_VARIANT,
        iv,
        tag_length: AEAD_TAG_BYTES,
        additional_data,
    })
}
/// Runs an AES-family cipher job: encryption or decryption, with the tag an AEAD carries.
pub(super) fn aes_cipher(request: AesRequest) -> Result<Vec<u8>, openssl::error::ErrorStack> {
    if KEY_WRAP_VARIANTS.contains(&request.variant) {
        return aes_key_wrap(request);
    }
    let (cipher, authenticated) = aes_cipher_for(request.variant);
    let direction = if request.encrypt {
        Mode::Encrypt
    } else {
        Mode::Decrypt
    };
    let mut crypter = Crypter::new(cipher, direction, &request.key, Some(&request.iv))?;
    if authenticated && !request.additional_data.is_empty() {
        crypter.aad_update(&request.additional_data)?;
    }
    let input = if authenticated && !request.encrypt {
        let split = request.data.len().saturating_sub(request.tag_length);
        let (ciphertext, tag) = request.data.split_at(split);
        crypter.set_tag(tag)?;
        ciphertext
    } else {
        request.data.as_slice()
    };
    let mut output = vec![0; input.len() + cipher.block_size()];
    let mut written = crypter.update(input, &mut output)?;
    written += crypter.finalize(&mut output[written..])?;
    output.truncate(written);
    if authenticated && request.encrypt {
        let mut tag = vec![0; request.tag_length];
        crypter.get_tag(&mut tag)?;
        output.extend_from_slice(&tag);
    }
    Ok(output)
}
/// The OpenSSL cipher of a variant, and whether it authenticates. An unnamed variant uses
/// AES-128-CBC without authentication.
fn aes_cipher_for(variant: u32) -> (Cipher, bool) {
    AES_CIPHERS
        .iter()
        .find(|row| row.0 == variant)
        .map_or_else(|| (Cipher::aes_128_cbc(), false), |row| ((row.1)(), row.2))
}
fn aes_key_wrap(request: AesRequest) -> Result<Vec<u8>, openssl::error::ErrorStack> {
    let cipher = key_wrap_cipher(request.variant);
    let input_blocks = request.data.len() / WRAP_HALF;
    let n = if request.encrypt {
        input_blocks
    } else {
        input_blocks.saturating_sub(1)
    };
    if !request.data.len().is_multiple_of(WRAP_HALF) || n < WRAP_MIN_HALVES {
        return Err(openssl::error::ErrorStack::get());
    }
    let halves = request.data.as_chunks::<WRAP_HALF>().0.to_vec();
    if request.encrypt {
        wrap_key(cipher, &request.key, halves, n)
    } else {
        unwrap_key(cipher, &request.key, halves, n)
    }
}
fn key_wrap_cipher(variant: u32) -> Cipher {
    KEY_WRAP_CIPHERS
        .iter()
        .find(|row| row.0 == variant)
        .map_or_else(Cipher::aes_256_ecb, |row| (row.1)())
}
/// RFC 3394 wrapping of the key halves: the initial value, then the wrapped halves.
fn wrap_key(
    cipher: Cipher,
    key: &[u8],
    mut halves: Vec<Half>,
    n: usize,
) -> Result<Vec<u8>, openssl::error::ErrorStack> {
    let mut a = [WRAP_IV; WRAP_HALF];
    for j in 0..WRAP_STEPS {
        for (i, half) in halves.iter_mut().enumerate() {
            let mut block = [0u8; AES_BLOCK];
            block[..WRAP_HALF].copy_from_slice(&a);
            block[WRAP_HALF..].copy_from_slice(half);
            let mut encrypted = key_wrap_block(cipher, key, &block, Mode::Encrypt)?;
            let t = j * n as u64 + i as u64 + 1;
            for (byte, mask) in encrypted[..WRAP_HALF].iter_mut().zip(t.to_be_bytes()) {
                *byte ^= mask;
            }
            a.copy_from_slice(&encrypted[..WRAP_HALF]);
            half.copy_from_slice(&encrypted[WRAP_HALF..]);
        }
    }
    let mut output = Vec::with_capacity((n + 1) * WRAP_HALF);
    output.extend_from_slice(&a);
    for half in &halves {
        output.extend_from_slice(half);
    }
    Ok(output)
}
/// RFC 3394 unwrapping: the key halves, once the initial value checks out.
fn unwrap_key(
    cipher: Cipher,
    key: &[u8],
    mut halves: Vec<Half>,
    n: usize,
) -> Result<Vec<u8>, openssl::error::ErrorStack> {
    let mut a = halves.remove(0);
    unwrap_halves(cipher, key, &mut a, &mut halves, n)?;
    if a != [WRAP_IV; WRAP_HALF] {
        return Err(openssl::error::ErrorStack::get());
    }
    let mut output = Vec::with_capacity(n * WRAP_HALF);
    for half in &halves {
        output.extend_from_slice(half);
    }
    Ok(output)
}
fn unwrap_halves(
    cipher: Cipher,
    key: &[u8],
    a: &mut Half,
    halves: &mut [Half],
    n: usize,
) -> Result<(), openssl::error::ErrorStack> {
    for j in (0..WRAP_STEPS).rev() {
        for i in (0..n).rev() {
            let t = j * n as u64 + i as u64 + 1;
            let mut block = [0u8; AES_BLOCK];
            for ((out, left), right) in block[..WRAP_HALF].iter_mut().zip(*a).zip(t.to_be_bytes()) {
                *out = left ^ right;
            }
            block[WRAP_HALF..].copy_from_slice(&halves[i]);
            let decrypted = key_wrap_block(cipher, key, &block, Mode::Decrypt)?;
            a.copy_from_slice(&decrypted[..WRAP_HALF]);
            halves[i].copy_from_slice(&decrypted[WRAP_HALF..]);
        }
    }
    Ok(())
}
/// One block through the unpadded ECB key-wrap cipher.
fn key_wrap_block(
    cipher: Cipher,
    key: &[u8],
    block: &[u8; AES_BLOCK],
    mode: Mode,
) -> Result<[u8; AES_BLOCK], openssl::error::ErrorStack> {
    let mut crypter = Crypter::new(cipher, mode, key, None)?;
    crypter.pad(false);
    let mut output = [0u8; CRYPTER_SCRATCH];
    let length = crypter.update(block, &mut output)?;
    let length = length + crypter.finalize(&mut output[length..])?;
    let mut result = [0u8; AES_BLOCK];
    result.copy_from_slice(&output[..length]);
    Ok(result)
}
