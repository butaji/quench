//! PBKDF2, scrypt and HKDF, synchronous and with a completion callback.

use crate::modules::util_shared_vm::{out_of_range, Decoration};
use super::callback_argument;
use super::errors::{self, CryptoError};
use crate::modules::crypto_error_shared_vm;
use crate::modules::crypto_secret_job_shared_vm::{Derivation, Derived, derive_async};
use crate::modules::js::{Context, Outcome, arg, get, is_undefined};
use quench_runtime::{RootId, RootedError};

/// The job failure message a derivation reports.
pub(crate) const DERIVE_FAILED: &str = "Deriving bits failed";
/// HKDF's `info` limit (RFC 5869 leaves it open; Node bounds it).
const HKDF_MAX_INFO_BYTES: usize = 1024;
const INT32_MAX: f64 = i32::MAX as f64;
const UINT32_MAX: f64 = u32::MAX as f64;

/// scrypt's defaults: `N`, `r`, `p` and the memory bound (32 MiB).
const SCRYPT_COST: f64 = 16_384.0;
const SCRYPT_BLOCK_SIZE: f64 = 8.0;
const SCRYPT_PARALLELIZATION: f64 = 1.0;
const SCRYPT_MAX_MEMORY: f64 = (32 << 20) as f64;
/// The width of one OpenSSL error string.
const ERROR_TEXT_BYTES: usize = 256;
/// `pbkdf2(password, salt, iterations, keylen, digest, callback)`: its argument slots.
const PBKDF2_ITERATIONS_ARG: usize = 2;
const PBKDF2_KEYLEN_ARG: usize = 3;
const PBKDF2_DIGEST_ARG: usize = 4;
const PBKDF2_CALLBACK_ARG: usize = 5;
/// `scrypt(password, salt, keylen[, options], callback)`: its argument slots.
const SCRYPT_KEYLEN_ARG: usize = 2;
const SCRYPT_OPTIONS_ARG: usize = 3;
const SCRYPT_CALLBACK_ARG: usize = 4;
/// `hkdf(digest, ikm, salt, info, keylen, callback)`: its argument slots.
const HKDF_SALT_ARG: usize = 2;
const HKDF_INFO_ARG: usize = 3;
const HKDF_LENGTH_ARG: usize = 4;
const HKDF_CALLBACK_ARG: usize = 5;

fn derive_failed(c: &mut Context<'_>, stack: &openssl::error::ErrorStack) -> RootedError {
    crypto_error_shared_vm::job_failure(c, stack, DERIVE_FAILED)
}

fn digest(
    c: &mut Context<'_>,
    name: &str,
) -> Result<std::sync::Arc<crate::modules::crypto_digest::Digest>, RootedError> {
    super::hash::digest_by_name(c, name)
        .map_err(|_| errors::throw(c, CryptoError::InvalidDigest(Some(name))))
}

// ---- PBKDF2 --------------------------------------------------------------------------

struct Pbkdf2Parameters {
    digest: std::sync::Arc<crate::modules::crypto_digest::Digest>,
    password: Vec<u8>,
    salt: Vec<u8>,
    iterations: u32,
    length: usize,
}

fn pbkdf2_parameters(
    c: &mut Context<'_>,
    args: &[RootId],
) -> Result<Pbkdf2Parameters, RootedError> {
    let (password, salt, iterations, length, digest_name) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, PBKDF2_ITERATIONS_ARG),
        arg(c, args, PBKDF2_KEYLEN_ARG),
        arg(c, args, PBKDF2_DIGEST_ARG),
    );
    let name = super::string_argument(c, digest_name, "digest")?;
    let undefined = c.undefined();
    let password = super::binary_like(c, password, "password", undefined)?;
    let salt = super::binary_like(c, salt, "salt", undefined)?;
    let iterations = super::integer_argument(c, iterations, "iterations", 1.0, INT32_MAX)? as u32;
    let length = super::integer_argument(c, length, "keylen", 0.0, INT32_MAX)? as usize;
    let digest = digest(c, &name)?;
    Ok(Pbkdf2Parameters {
        digest,
        password,
        salt,
        iterations,
        length,
    })
}

fn pbkdf2_bytes(c: &mut Context<'_>, parameters: Pbkdf2Parameters) -> Outcome {
    let Pbkdf2Parameters {
        digest,
        password,
        salt,
        iterations,
        length,
    } = parameters;
    let bytes = pbkdf2_output(c, &digest, &password, &salt, iterations, length)?;
    super::buffer(c, bytes)
}

/// PBKDF2's output bytes for a digest already fetched.
fn pbkdf2_output(
    c: &mut Context<'_>,
    digest: &crate::modules::crypto_digest::Digest,
    password: &[u8],
    salt: &[u8],
    iterations: u32,
    length: usize,
) -> Result<Vec<u8>, RootedError> {
    let derived = crate::modules::crypto_pbkdf2::derive(digest, password, salt, iterations, length);
    Ok(derived.map_err(|stack| derive_failed(c, &stack))?.to_vec())
}

/// `crypto.pbkdf2Sync(password, salt, iterations, keylen, digest)`.
pub(crate) fn pbkdf2_sync(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let parameters = pbkdf2_parameters(c, args)?;
    pbkdf2_bytes(c, parameters)
}

/// `crypto.pbkdf2(password, salt, iterations, keylen, digest, callback)`.
pub(crate) fn pbkdf2(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let mut inputs: Vec<RootId> = (0..PBKDF2_CALLBACK_ARG)
        .map(|index| arg(c, args, index))
        .collect();
    let mut callback = arg(c, args, PBKDF2_CALLBACK_ARG);
    if c.is_callable_rooted(inputs[PBKDF2_DIGEST_ARG])? {
        callback = inputs[PBKDF2_DIGEST_ARG];
        inputs[PBKDF2_DIGEST_ARG] = c.undefined();
    }
    let Pbkdf2Parameters {
        digest,
        password,
        salt,
        iterations,
        length,
    } = pbkdf2_parameters(c, &inputs)?;
    let callback = callback_argument(c, callback, "callback")?;
    let derive: Derivation = Box::new(move || {
        crate::modules::crypto_pbkdf2::derive(&digest, &password, &salt, iterations, length)
    });
    derive_async(c, "PBKDF2REQUEST", Derived::Buffer, derive, callback)
}

// ---- scrypt --------------------------------------------------------------------------

struct ScryptParameters {
    password: Vec<u8>,
    salt: Vec<u8>,
    length: usize,
    cost: u64,
    block_size: u64,
    parallelization: u64,
    max_memory: u64,
}

/// One scrypt parameter and its long-form alias (`N`/`cost`, ...): either, never both.
fn scrypt_option(
    c: &mut Context<'_>,
    options: RootId,
    short: &str,
    long: &str,
    default: f64,
) -> Result<f64, RootedError> {
    let short_value = get(c, options, short)?;
    let mut value = default;
    let has_short = !is_undefined(c, short_value);
    if has_short {
        value = super::integer_argument(c, short_value, short, 0.0, UINT32_MAX)?;
    }
    let long_value = get(c, options, long)?;
    if !is_undefined(c, long_value) {
        if has_short {
            return Err(errors::throw(c, CryptoError::ScryptInvalidParameter));
        }
        value = super::integer_argument(c, long_value, long, 0.0, UINT32_MAX)?;
    }
    Ok(if value == 0.0 { default } else { value })
}

fn scrypt_parameters(
    c: &mut Context<'_>,
    args: &[RootId],
) -> Result<ScryptParameters, RootedError> {
    let (password, salt, length, options) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, SCRYPT_KEYLEN_ARG),
        arg(c, args, SCRYPT_OPTIONS_ARG),
    );
    let undefined = c.undefined();
    let password = super::binary_like(c, password, "password", undefined)?;
    let salt = super::binary_like(c, salt, "salt", undefined)?;
    let length = super::integer_argument(c, length, "keylen", 0.0, INT32_MAX)? as usize;
    let (cost, block_size, parallelization, max_memory) = scrypt_limits(c, options)?;
    let parameters = ScryptParameters {
        password,
        salt,
        length,
        cost: cost as u64,
        block_size: block_size as u64,
        parallelization: parallelization as u64,
        max_memory: max_memory as u64,
    };
    check_scrypt_parameters(c, &parameters)?;
    Ok(parameters)
}

/// The cost, block size, parallelization and memory limit `options` sets, each defaulted.
fn scrypt_limits(
    c: &mut Context<'_>,
    options: RootId,
) -> Result<(f64, f64, f64, f64), RootedError> {
    if !c.truthy_rooted(options)? || !c.is_object_rooted(options)? {
        return Ok((
            SCRYPT_COST,
            SCRYPT_BLOCK_SIZE,
            SCRYPT_PARALLELIZATION,
            SCRYPT_MAX_MEMORY,
        ));
    }
    let cost = scrypt_option(c, options, "N", "cost", SCRYPT_COST)?;
    let block_size = scrypt_option(c, options, "r", "blockSize", SCRYPT_BLOCK_SIZE)?;
    let parallelization =
        scrypt_option(c, options, "p", "parallelization", SCRYPT_PARALLELIZATION)?;
    let max_memory = scrypt_max_memory(c, options)?;
    Ok((cost, block_size, parallelization, max_memory))
}

/// The `maxmem` option's limit; absent or `0` means the default.
fn scrypt_max_memory(c: &mut Context<'_>, options: RootId) -> Result<f64, RootedError> {
    let memory = get(c, options, "maxmem")?;
    if is_undefined(c, memory) {
        return Ok(SCRYPT_MAX_MEMORY);
    }
    let maximum = crate::modules::util_shared_vm::MAX_SAFE_INTEGER;
    let max_memory = super::integer_argument(c, memory, "maxmem", 0.0, maximum)?;
    Ok(if max_memory == 0.0 {
        SCRYPT_MAX_MEMORY
    } else {
        max_memory
    })
}

/// Checks the parameters alone; OpenSSL's reason is thrown when it rejects them.
fn check_scrypt_parameters(
    c: &mut Context<'_>,
    parameters: &ScryptParameters,
) -> Result<(), RootedError> {
    // EVP_PBE_scrypt with no output checks the parameters alone.
    // SAFETY: a null key asks only for the parameter check; the slices outlive the call.
    let valid = unsafe {
        openssl_sys::EVP_PBE_scrypt(
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
            parameters.cost,
            parameters.block_size,
            parameters.parallelization,
            parameters.max_memory,
            std::ptr::null_mut(),
            0,
        )
    } == 1;
    if valid {
        return Ok(());
    }
    let stack = openssl::error::ErrorStack::get();
    let reason = stack
        .errors()
        .first()
        .map(|error| crypto_error_shared_vm::message(error.code(), ERROR_TEXT_BYTES));
    Err(errors::throw(c, CryptoError::InvalidScryptParams(reason)))
}

/// scrypt's derived key (none for a zero length, which OpenSSL refuses).
fn scrypt_key(parameters: &ScryptParameters) -> Result<Vec<u8>, openssl::error::ErrorStack> {
    let mut key = vec![0; parameters.length];
    if !key.is_empty() {
        openssl::pkcs5::scrypt(
            &parameters.password,
            &parameters.salt,
            parameters.cost,
            parameters.block_size,
            parameters.parallelization,
            parameters.max_memory,
            &mut key,
        )?;
    }
    Ok(key)
}

fn scrypt_bytes(c: &mut Context<'_>, parameters: ScryptParameters) -> Outcome {
    let key = scrypt_key(&parameters).map_err(|stack| derive_failed(c, &stack))?;
    super::buffer(c, key)
}

/// `crypto.scryptSync(password, salt, keylen[, options])`.
pub(crate) fn scrypt_sync(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let parameters = scrypt_parameters(c, args)?;
    scrypt_bytes(c, parameters)
}

/// `crypto.scrypt(password, salt, keylen[, options], callback)`.
pub(crate) fn scrypt(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let mut inputs: Vec<RootId> = (0..SCRYPT_CALLBACK_ARG)
        .map(|index| arg(c, args, index))
        .collect();
    let mut callback = arg(c, args, SCRYPT_CALLBACK_ARG);
    if c.is_callable_rooted(inputs[SCRYPT_OPTIONS_ARG])? {
        callback = inputs[SCRYPT_OPTIONS_ARG];
        inputs[SCRYPT_OPTIONS_ARG] = c.undefined();
    }
    let parameters = scrypt_parameters(c, &inputs)?;
    let callback = callback_argument(c, callback, "callback")?;
    let derive: Derivation = Box::new(move || {
        scrypt_key(&parameters).map(crate::modules::crypto_secret_material::Material::new)
    });
    derive_async(c, "SCRYPTREQUEST", Derived::Buffer, derive, callback)
}

// ---- HKDF ----------------------------------------------------------------------------

/// Node's `validateByteSource`: a string (UTF-8), an ArrayBuffer or a view.
fn byte_source(c: &mut Context<'_>, value: RootId, name: &str) -> Result<Vec<u8>, RootedError> {
    if super::is_string(c, value) {
        let undefined = c.undefined();
        return super::string_bytes(c, value, undefined);
    }
    super::buffer_bytes(c, value).ok_or_else(|| {
        errors::invalid_type(
            c,
            value,
            name,
            "of type string or an instance of ArrayBuffer, TypedArray, DataView, or Buffer",
        )
    })
}

/// HKDF's input keying material: a secret KeyObject, a string or bytes.
fn input_key(c: &mut Context<'_>, value: RootId) -> Result<Vec<u8>, RootedError> {
    if let Some(bytes) = super::keys::key_object_secret(c, value)? {
        return Ok(bytes);
    }
    if super::is_string(c, value) {
        let undefined = c.undefined();
        return super::string_bytes(c, value, undefined);
    }
    super::buffer_bytes(c, value).ok_or_else(|| {
        let expected = "of type string or an instance of SecretKeyObject, ArrayBuffer, TypedArray, DataView, or Buffer";
        errors::invalid_type(c, value, "ikm", expected)
    })
}

struct HkdfParameters {
    digest: String,
    key: Vec<u8>,
    salt: Vec<u8>,
    info: Vec<u8>,
    length: usize,
}

fn hkdf_parameters(c: &mut Context<'_>, args: &[RootId]) -> Result<HkdfParameters, RootedError> {
    let (digest_name, key, salt, info, length) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, HKDF_SALT_ARG),
        arg(c, args, HKDF_INFO_ARG),
        arg(c, args, HKDF_LENGTH_ARG),
    );
    let digest = super::string_argument(c, digest_name, "digest")?;
    let key = input_key(c, key)?;
    let salt = byte_source(c, salt, "salt")?;
    let info_bytes = byte_source(c, info, "info")?;
    let maximum = crate::modules::util_shared_vm::MAX_SAFE_INTEGER;
    let length = super::integer_argument(c, length, "length", 0.0, maximum)? as usize;
    if info_bytes.len() > HKDF_MAX_INFO_BYTES {
        let size = c.number(info_bytes.len() as f64);
        return Err(out_of_range(
            c,
            "info",
            &format!("must not contain more than {HKDF_MAX_INFO_BYTES} bytes"),
            size, Decoration::Shown));
    }
    Ok(HkdfParameters {
        digest,
        key,
        salt,
        info: info_bytes,
        length,
    })
}

/// HKDF's output bytes, for `hkdf` and WebCrypto's `deriveBits`.
pub(crate) fn hkdf_derive(
    c: &mut Context<'_>,
    digest_name: &str,
    key: &[u8],
    salt: &[u8],
    info: &[u8],
    length: usize,
) -> Result<Vec<u8>, RootedError> {
    let digest = hkdf_digest(c, digest_name, length)?;
    let derived = crate::modules::crypto_hkdf::derive(&digest, key, salt, info, length);
    Ok(derived.map_err(|stack| derive_failed(c, &stack))?.to_vec())
}

/// HKDF's digest by name, which can derive `length` bytes (`HKDFJob`'s construction).
fn hkdf_digest(
    c: &mut Context<'_>,
    digest_name: &str,
    length: usize,
) -> Result<std::sync::Arc<crate::modules::crypto_digest::Digest>, RootedError> {
    let digest = digest(c, digest_name)?;
    if length > crate::modules::crypto_hkdf::maximum(&digest) {
        return Err(errors::throw(c, CryptoError::InvalidKeyLength));
    }
    Ok(digest)
}

/// PBKDF2's output bytes, for WebCrypto's `deriveBits`.
pub(crate) fn pbkdf2_derive(
    c: &mut Context<'_>,
    digest_name: &str,
    password: &[u8],
    salt: &[u8],
    iterations: u32,
    length: usize,
) -> Result<Vec<u8>, RootedError> {
    let digest = digest(c, digest_name)?;
    pbkdf2_output(c, &digest, password, salt, iterations, length)
}

fn hkdf_bytes(c: &mut Context<'_>, parameters: HkdfParameters) -> Outcome {
    let HkdfParameters {
        digest,
        key,
        salt,
        info,
        length,
    } = parameters;
    let bytes = hkdf_derive(c, &digest, &key, &salt, &info, length)?;
    super::array_buffer(c, bytes)
}

/// `crypto.hkdfSync(digest, ikm, salt, info, keylen)`.
pub(crate) fn hkdf_sync(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let parameters = hkdf_parameters(c, args)?;
    hkdf_bytes(c, parameters)
}

/// `crypto.hkdf(digest, ikm, salt, info, keylen, callback)`.
pub(crate) fn hkdf(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let HkdfParameters {
        digest,
        key,
        salt,
        info,
        length,
    } = hkdf_parameters(c, args)?;
    let callback = arg(c, args, HKDF_CALLBACK_ARG);
    let callback = callback_argument(c, callback, "callback")?;
    // The digest and length are checked before the job runs: an invalid one throws (`HKDFJob`).
    let digest = hkdf_digest(c, &digest, length)?;
    let derive: Derivation =
        Box::new(move || crate::modules::crypto_hkdf::derive(&digest, &key, &salt, &info, length));
    derive_async(
        c,
        "DERIVEBITSREQUEST",
        Derived::ArrayBuffer,
        derive,
        callback,
    )
}
