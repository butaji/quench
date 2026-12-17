//! PBKDF2, scrypt and HKDF, synchronous and with a completion callback. Each is one [`Kdf`]
//! instance (its arguments, checks and derivation); the entry points are generic over it.

use super::callback_argument;
use super::errors::{self, CryptoError};
use crate::modules::crypto_error_shared_vm;
use crate::modules::crypto_secret_job_shared_vm::{derive_async, Derivation, Derived};
use crate::modules::crypto_secret_material::Material;
use crate::modules::js::{arg, get, is_undefined, Context, Outcome};
use crate::modules::util_shared_vm::{out_of_range, Decoration};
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

/// A derivation's bytes, or the job's failure when OpenSSL rejects it.
fn derived_bytes(
    c: &mut Context<'_>,
    derived: Result<Material, openssl::error::ErrorStack>,
) -> Result<Material, RootedError> {
    derived.map_err(|stack| derive_failed(c, &stack))
}

fn digest(
    c: &mut Context<'_>,
    name: &str,
) -> Result<std::sync::Arc<crate::modules::crypto_digest::Digest>, RootedError> {
    super::hash::digest_by_name(c, name)
        .map_err(|_| errors::throw(c, CryptoError::InvalidDigest(Some(name))))
}

/// One KDF the entries run: its arguments, its checks and its derivation.
trait Kdf: Sized {
    /// The async job's resource type.
    const TAG: &'static str;
    /// The argument slot of the callback.
    const CALLBACK_ARG: usize;
    /// The slot before the callback that a call may leave out, its callback taking that slot
    /// (`pbkdf2(..., digest, callback)`).
    const OPTIONAL_SLOT: Option<usize>;
    /// How the derived bytes reach JavaScript.
    const OUTPUT: Derived;

    /// The arguments before the callback, validated.
    fn parameters(c: &mut Context<'_>, args: &[RootId]) -> Result<Self, RootedError>;
    /// The derivation, once the checks that need the callback too have passed.
    fn derivation(self, c: &mut Context<'_>) -> Result<Derivation, RootedError>;
}

/// The synchronous entry of a KDF: its bytes as the value of its output kind.
fn sync_entry<K: Kdf>(c: &mut Context<'_>, args: &[RootId]) -> Outcome {
    let parameters = K::parameters(c, args)?;
    let derivation = parameters.derivation(c)?;
    let bytes = derived_bytes(c, derivation())?;
    match K::OUTPUT {
        Derived::Buffer => super::buffer(c, bytes.to_vec()),
        Derived::ArrayBuffer => super::array_buffer(c, bytes.to_vec()),
    }
}

/// The callback entry of a KDF: its bytes reach the callback from the native pool.
fn async_entry<K: Kdf>(c: &mut Context<'_>, args: &[RootId]) -> Outcome {
    let mut inputs: Vec<RootId> = (0..K::CALLBACK_ARG)
        .map(|index| arg(c, args, index))
        .collect();
    let mut callback = arg(c, args, K::CALLBACK_ARG);
    if let Some(slot) = K::OPTIONAL_SLOT {
        if c.is_callable_rooted(inputs[slot])? {
            callback = inputs[slot];
            inputs[slot] = c.undefined();
        }
    }
    let parameters = K::parameters(c, &inputs)?;
    let callback = callback_argument(c, callback, "callback")?;
    let derivation = parameters.derivation(c)?;
    derive_async(c, K::TAG, K::OUTPUT, derivation, callback)
}

// ---- PBKDF2 --------------------------------------------------------------------------

struct Pbkdf2Parameters {
    digest: std::sync::Arc<crate::modules::crypto_digest::Digest>,
    password: Vec<u8>,
    salt: Vec<u8>,
    iterations: u32,
    length: usize,
}

impl Kdf for Pbkdf2Parameters {
    const TAG: &'static str = "PBKDF2REQUEST";
    const CALLBACK_ARG: usize = PBKDF2_CALLBACK_ARG;
    const OPTIONAL_SLOT: Option<usize> = Some(PBKDF2_DIGEST_ARG);
    const OUTPUT: Derived = Derived::Buffer;

    fn parameters(c: &mut Context<'_>, args: &[RootId]) -> Result<Self, RootedError> {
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
        let iterations =
            super::integer_argument(c, iterations, "iterations", 1.0, INT32_MAX)? as u32;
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

    fn derivation(self, _: &mut Context<'_>) -> Result<Derivation, RootedError> {
        let Pbkdf2Parameters {
            digest,
            password,
            salt,
            iterations,
            length,
        } = self;
        let derivation: Derivation = Box::new(move || {
            crate::modules::crypto_pbkdf2::derive(&digest, &password, &salt, iterations, length)
        });
        Ok(derivation)
    }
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
    let derived =
        crate::modules::crypto_pbkdf2::derive(&digest, password, salt, iterations, length);
    Ok(derived_bytes(c, derived)?.to_vec())
}

/// `crypto.pbkdf2Sync(password, salt, iterations, keylen, digest)`.
pub(crate) fn pbkdf2_sync(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    sync_entry::<Pbkdf2Parameters>(c, args)
}

/// `crypto.pbkdf2(password, salt, iterations, keylen, digest, callback)`.
pub(crate) fn pbkdf2(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    async_entry::<Pbkdf2Parameters>(c, args)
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

impl Kdf for ScryptParameters {
    const TAG: &'static str = "SCRYPTREQUEST";
    const CALLBACK_ARG: usize = SCRYPT_CALLBACK_ARG;
    const OPTIONAL_SLOT: Option<usize> = Some(SCRYPT_OPTIONS_ARG);
    const OUTPUT: Derived = Derived::Buffer;

    fn parameters(c: &mut Context<'_>, args: &[RootId]) -> Result<Self, RootedError> {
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

    fn derivation(self, _: &mut Context<'_>) -> Result<Derivation, RootedError> {
        let derivation: Derivation = Box::new(move || scrypt_key(&self).map(Material::new));
        Ok(derivation)
    }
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

/// `crypto.scryptSync(password, salt, keylen[, options])`.
pub(crate) fn scrypt_sync(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    sync_entry::<ScryptParameters>(c, args)
}

/// `crypto.scrypt(password, salt, keylen[, options], callback)`.
pub(crate) fn scrypt(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    async_entry::<ScryptParameters>(c, args)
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

impl Kdf for HkdfParameters {
    const TAG: &'static str = "DERIVEBITSREQUEST";
    const CALLBACK_ARG: usize = HKDF_CALLBACK_ARG;
    const OPTIONAL_SLOT: Option<usize> = None;
    const OUTPUT: Derived = Derived::ArrayBuffer;

    fn parameters(c: &mut Context<'_>, args: &[RootId]) -> Result<Self, RootedError> {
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
                size,
                Decoration::Shown,
            ));
        }
        Ok(HkdfParameters {
            digest,
            key,
            salt,
            info: info_bytes,
            length,
        })
    }

    fn derivation(self, c: &mut Context<'_>) -> Result<Derivation, RootedError> {
        let HkdfParameters {
            digest,
            key,
            salt,
            info,
            length,
        } = self;
        // The digest and length are checked before the job runs: an invalid one throws (`HKDFJob`).
        let digest = hkdf_digest(c, &digest, length)?;
        let derivation: Derivation = Box::new(move || {
            crate::modules::crypto_hkdf::derive(&digest, &key, &salt, &info, length)
        });
        Ok(derivation)
    }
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
    Ok(derived_bytes(c, derived)?.to_vec())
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

/// `crypto.hkdfSync(digest, ikm, salt, info, keylen)`.
pub(crate) fn hkdf_sync(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    sync_entry::<HkdfParameters>(c, args)
}

/// `crypto.hkdf(digest, ikm, salt, info, keylen, callback)`.
pub(crate) fn hkdf(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    async_entry::<HkdfParameters>(c, args)
}
