//! `ECDH`, `DiffieHellman`, `DiffieHellmanGroup`, `crypto.diffieHellman()` and
//! `getCurves()`.

#[path = "dh/ecdh.rs"]
mod ecdh;
#[path = "dh/finite_field.rs"]
mod finite_field;

pub(crate) use ecdh::{
    Ecdh, ecdh_constructor, ecdh_generate_keys, ecdh_get_private_key, ecdh_get_public_key,
    ecdh_set_private_key, ecdh_set_public_key,
};
pub(crate) use finite_field::{
    DiffieHellman, dh_generate_keys, dh_get_generator, dh_get_prime, dh_get_private_key,
    dh_get_public_key, dh_set_private_key, dh_set_public_key, diffie_hellman_group_constructor,
};

use super::errors::{self, CryptoError};
use super::keys::Key;
use super::{Class, construct_if_called};
use crate::host::shared_vm::MarkedOperation;
use crate::modules::crypto_asymmetric::OwnedKey;
use crate::modules::js::{Context, Outcome, arg, get, put};
use finite_field::PeerError;
use openssl::bn::{BigNum, BigNumContext};
use quench_runtime::{RootId, RootedError};
use std::ffi::{CStr, c_char, c_int};
use std::sync::Arc;

/// The generator a DiffieHellman uses when none is given.
const DEFAULT_GENERATOR: u32 = 2;
/// `new DiffieHellman(sizeOrKey, keyEncoding, generator, generatorEncoding)`: the arguments
/// `crypto.createDiffieHellman` forwards.
const DIFFIE_HELLMAN_ARGS: usize = 4;
/// `DiffieHellman` constructor argument slots of the generator and its encoding.
const GENERATOR_ARG: usize = 2;
const GENERATOR_ENCODING_ARG: usize = 3;
/// `ECDH.convertKey(key, curve, inputEncoding, outputEncoding, format)`: the encoding and
/// format slots.
const CONVERT_KEY_INPUT_ENCODING_ARG: usize = 2;
const CONVERT_KEY_OUTPUT_ENCODING_ARG: usize = 3;
const CONVERT_KEY_FORMAT_ARG: usize = 4;
/// `computeSecret(otherPublicKey, inputEncoding, outputEncoding)`'s output encoding slot,
/// shared by `ECDH` and `DiffieHellman`.
const COMPUTE_SECRET_OUTPUT_ENCODING_ARG: usize = 2;
/// The two key options `crypto.diffieHellman({ privateKey, publicKey })` reads, in Node's order.
const STATELESS_KEY_OPTIONS: [&str; 2] = ["privateKey", "publicKey"];
/// `EC_builtin_curve`, from openssl/ec.h.
#[repr(C)]
struct BuiltinCurve {
    nid: c_int,
    comment: *const c_char,
}

unsafe extern "C" {
    fn EC_get_builtin_curves(curves: *mut BuiltinCurve, count: usize) -> usize;
}

/// `encode(buffer, encoding)`: a string unless the encoding is absent or `'buffer'`.
fn encode(c: &mut Context<'_>, bytes: Vec<u8>, encoding: RootId) -> Outcome {
    super::encode_output(c, bytes, encoding)
}

// ---- ECDH ----------------------------------------------------------------------------

/// `ecdh.computeSecret(otherPublicKey[, inputEncoding][, outputEncoding])`.
pub(crate) fn ecdh_compute_secret(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (key, input_encoding, output_encoding) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, COMPUTE_SECRET_OUTPUT_ENCODING_ARG),
    );
    let peer = super::binary_like(c, key, "key", input_encoding)?;
    let secret = ecdh::ecdh(c, this, |state| ecdh::ecdh_secret(state, &peer))?;
    match secret {
        Some(secret) => encode(c, secret, output_encoding),
        None => Err(errors::throw(c, CryptoError::EcdhInvalidPublicKey)),
    }
}

/// `ECDH.convertKey(key, curve[, inputEncoding[, outputEncoding[, format]]])`.
pub(crate) fn ecdh_convert_key(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (key, curve, input_encoding, output_encoding, format) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, CONVERT_KEY_INPUT_ENCODING_ARG),
        arg(c, args, CONVERT_KEY_OUTPUT_ENCODING_ARG),
        arg(c, args, CONVERT_KEY_FORMAT_ARG),
    );
    let name = super::string_argument(c, curve, "curve")?;
    let bytes = super::binary_like(c, key, "key", input_encoding)?;
    let form = ecdh::point_format(c, format)?;
    let Some(group) = ecdh::curve_group(&name) else {
        return Err(errors::throw(c, CryptoError::InvalidCurve));
    };
    let converted = ecdh::public_point(&group, &bytes).and_then(|point| {
        let mut context = BigNumContext::new().ok()?;
        point.to_bytes(&group, form, &mut context).ok()
    });
    match converted {
        Some(bytes) => encode(c, bytes, output_encoding),
        None => Err(errors::throw(
            c,
            CryptoError::OperationFailed("Failed to convert Buffer to EC_POINT"),
        )),
    }
}

// ---- Finite-field Diffie-Hellman -----------------------------------------------------

/// `dh.computeSecret(otherPublicKey[, inputEncoding][, outputEncoding])`.
pub(crate) fn dh_compute_secret(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (key, input_encoding, output_encoding) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, COMPUTE_SECRET_OUTPUT_ENCODING_ARG),
    );
    let peer = super::binary_like(c, key, "key", input_encoding)?;
    let secret = finite_field::dh(c, this, |state| finite_field::dh_secret(state, &peer))?;
    match secret {
        Ok(Some(secret)) => encode(c, secret, output_encoding),
        Ok(None) => Err(errors::throw(
            c,
            CryptoError::InvalidStateMessage("No private key - did you forget to generate one?"),
        )),
        Err(error) => Err(peer_error(c, error)),
    }
}

/// The error a peer's public value raises.
fn peer_error(c: &mut Context<'_>, error: PeerError) -> RootedError {
    match error {
        PeerError::TooSmall => errors::throw(
            c,
            CryptoError::InvalidKeyLengthMessage("Supplied key is too small"),
        ),
        PeerError::TooLarge => errors::throw(
            c,
            CryptoError::InvalidKeyType("Unspecified validation error"),
        ),
        PeerError::Invalid => errors::throw(c, CryptoError::InvalidKeyType("Invalid key")),
    }
}

/// `new DiffieHellman(sizeOrKey[, keyEncoding][, generator][, generatorEncoding])`.
pub(crate) fn diffie_hellman_constructor(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Outcome {
    if let Some(instance) = construct_if_called(c, this, Class::DiffieHellman, args)? {
        return Ok(instance);
    }
    let (size_or_key, key_encoding, generator, generator_encoding) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, GENERATOR_ARG),
        arg(c, args, GENERATOR_ENCODING_ARG),
    );
    if !finite_field::number_or_bytes(c, size_or_key)? {
        return Err(errors::invalid_type(
            c,
            size_or_key,
            "sizeOrKey",
            finite_field::GROUP_ARGUMENT_TYPES,
        ));
    }
    let size = size_argument(c, size_or_key)?;
    let (key_encoding, generator, generator_encoding) =
        shift_generator_argument(c, key_encoding, generator, generator_encoding)?;
    let generator = generator_value(c, generator, generator_encoding)?;
    let prime = prime_value(c, size, size_or_key, key_encoding, &generator)?;
    let state = DiffieHellman::new(prime, generator).map_err(|stack| errors::openssl(c, stack))?;
    finite_field::install_diffie_hellman(c, this, state)
}

/// The prime length of a numeric `sizeOrKey`, range-checked; `None` for a key.
fn size_argument(c: &mut Context<'_>, size_or_key: RootId) -> Result<Option<f64>, RootedError> {
    let size = c
        .rooted_value(size_or_key)
        .and_then(|value| value.as_number());
    if size.is_some() {
        super::integer_argument(
            c,
            size_or_key,
            "sizeOrKey",
            i32::MIN as f64,
            i32::MAX as f64,
        )?;
    }
    Ok(size)
}

/// A `keyEncoding` that names no encoding is the generator: the arguments after it shift back.
fn shift_generator_argument(
    c: &mut Context<'_>,
    key_encoding: RootId,
    generator: RootId,
    generator_encoding: RootId,
) -> Result<(RootId, RootId, RootId), RootedError> {
    if !c.truthy_rooted(key_encoding)? {
        return Ok((key_encoding, generator, generator_encoding));
    }
    let name = c.string_text(key_encoding)?;
    let encoding = name
        .as_deref()
        .is_some_and(|name| name == "buffer" || super::canonical_encoding(name).is_some());
    if encoding {
        return Ok((key_encoding, generator, generator_encoding));
    }
    Ok((c.undefined(), key_encoding, generator))
}

/// The generator, the default one when absent.
fn generator_value(
    c: &mut Context<'_>,
    generator: RootId,
    generator_encoding: RootId,
) -> Result<BigNum, RootedError> {
    if !c.truthy_rooted(generator)? {
        return BigNum::from_u32(DEFAULT_GENERATOR).map_err(|stack| errors::openssl(c, stack));
    }
    if let Some(number) = c
        .rooted_value(generator)
        .and_then(|value| value.as_number())
    {
        super::integer_argument(c, generator, "generator", i32::MIN as f64, i32::MAX as f64)?;
        return BigNum::from_u32(number as u32).map_err(|stack| errors::openssl(c, stack));
    }
    if finite_field::number_or_bytes(c, generator)? {
        let bytes = finite_field::group_bytes(c, generator, generator_encoding)?;
        return BigNum::from_slice(&bytes).map_err(|stack| errors::openssl(c, stack));
    }
    Err(errors::invalid_type(
        c,
        generator,
        "generator",
        finite_field::GROUP_ARGUMENT_TYPES,
    ))
}

/// The prime: a freshly generated one of `size` bits, else the group given by the argument.
fn prime_value(
    c: &mut Context<'_>,
    size: Option<f64>,
    size_or_key: RootId,
    key_encoding: RootId,
    generator: &BigNum,
) -> Result<BigNum, RootedError> {
    match size {
        Some(bits) => generated_prime(c, bits, generator),
        None => {
            let bytes = finite_field::group_bytes(c, size_or_key, key_encoding)?;
            BigNum::from_slice(&bytes).map_err(|stack| errors::openssl(c, stack))
        }
    }
}

/// `DH_generate_parameters` of `bits` bits for the generator's decimal value.
fn generated_prime(
    c: &mut Context<'_>,
    bits: f64,
    generator: &BigNum,
) -> Result<BigNum, RootedError> {
    // A negative size reaches OpenSSL as no bits, which it rejects as too small.
    let bits = if bits < 0.0 { 0 } else { bits as u32 };
    let generator_word = generator
        .to_dec_str()
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(DEFAULT_GENERATOR);
    let parameters = openssl::dh::Dh::generate_params(bits, generator_word)
        .map_err(|stack| errors::openssl(c, stack))?;
    parameters
        .prime_p()
        .to_owned()
        .map_err(|stack| errors::openssl(c, stack))
}

pub(crate) fn build(c: &mut Context<'_>) -> Result<Vec<(Class, RootId)>, RootedError> {
    let shared = finite_field::shared_methods();
    let diffie_hellman = finite_field::build_diffie_hellman(c, &shared)?;
    let group = finite_field::build_diffie_hellman_group(c, &shared)?;
    let ecdh = ecdh::build_ecdh(c)?;
    Ok(vec![
        (Class::DiffieHellman, diffie_hellman),
        (Class::DiffieHellmanGroup, group),
        (Class::Ecdh, ecdh),
    ])
}

/// Prototype methods Node shares between classes under their first owner's name:
/// `(member, host operation, function name)`.
fn define_named_methods(
    c: &mut Context<'_>,
    target: RootId,
    methods: &[(&str, MarkedOperation, &str)],
) -> Result<(), RootedError> {
    for &(member, operation, name) in methods {
        let function = c.host_function_named(operation.id(), name)?;
        put(c, target, member, function)?;
    }
    Ok(())
}

/// `crypto.createECDH(curve)`.
pub(crate) fn create_ecdh(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let constructor = super::class(c, Class::Ecdh)?;
    let curve = arg(c, args, 0);
    c.construct_rooted(constructor, constructor, &[curve])
}

/// `crypto.createDiffieHellman(...)`.
pub(crate) fn create_diffie_hellman(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let constructor = super::class(c, Class::DiffieHellman)?;
    let values: Vec<RootId> = (0..DIFFIE_HELLMAN_ARGS)
        .map(|index| arg(c, args, index))
        .collect();
    c.construct_rooted(constructor, constructor, &values)
}

/// `crypto.createDiffieHellmanGroup(name)` and `crypto.getDiffieHellman(name)`.
pub(crate) fn create_diffie_hellman_group(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Outcome {
    let constructor = super::class(c, Class::DiffieHellmanGroup)?;
    let name = arg(c, args, 0);
    c.construct_rooted(constructor, constructor, &[name])
}

/// The key types `crypto.diffieHellman()` derives with.
const DH_KEY_TYPES: [&str; 4] = ["dh", "ec", "x448", "x25519"];

/// `crypto.diffieHellman({ privateKey, publicKey })`.
pub(crate) fn stateless(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let options = arg(c, args, 0);
    super::object_argument(c, options, "options")?;
    let mut keys = Vec::with_capacity(STATELESS_KEY_OPTIONS.len());
    for name in STATELESS_KEY_OPTIONS {
        keys.push(key_option(c, options, name)?);
    }
    let (private, public) = stateless_pair(c, &keys[0], &keys[1])?;
    let secret = derive(private, public).map_err(|stack| errors::openssl(c, stack))?;
    super::buffer(c, secret)
}

/// The KeyObject an option names; the option must hold a key.
fn key_option(c: &mut Context<'_>, options: RootId, name: &str) -> Result<Arc<Key>, RootedError> {
    let value = get(c, options, name)?;
    match super::keys::key_object_key(c, value)? {
        Some(key) => Ok(key),
        None => Err(errors::invalid_value(
            c,
            value,
            &format!("options.{name}"),
            "is invalid",
        )),
    }
}

/// The private and public asymmetric halves of a `diffieHellman` pair, which must agree in type.
fn stateless_pair<'a>(
    c: &mut Context<'_>,
    private: &'a Key,
    public: &'a Key,
) -> Result<(&'a OwnedKey, &'a OwnedKey), RootedError> {
    if private.type_name() != "private" {
        return Err(errors::throw(
            c,
            CryptoError::InvalidKeyObjectType(private.type_name(), "private"),
        ));
    }
    if public.type_name() == "secret" {
        return Err(errors::throw(
            c,
            CryptoError::InvalidKeyObjectType(public.type_name(), "public or private"),
        ));
    }
    let (Some(private), Some(public)) = (private.asymmetric(), public.asymmetric()) else {
        return Err(RootedError::host("asymmetric keys expected"));
    };
    let types = (
        private.key_type().unwrap_or_default(),
        public.key_type().unwrap_or_default(),
    );
    if types.0 != types.1 || !DH_KEY_TYPES.contains(&types.0) {
        let pair = format!("{} and {}", types.0, types.1);
        return Err(errors::throw(
            c,
            CryptoError::IncompatibleKey("key types for Diffie-Hellman", &pair),
        ));
    }
    Ok((private, public))
}

/// `EVP_PKEY_derive` of a private key and a peer's public key.
pub(crate) fn derive(
    private: &OwnedKey,
    public: &OwnedKey,
) -> Result<Vec<u8>, openssl::error::ErrorStack> {
    let Some(key) = private.private_ref() else {
        return Err(openssl::error::ErrorStack::get());
    };
    let mut deriver = openssl::derive::Deriver::new(key)?;
    deriver.set_peer(public.public_ref())?;
    deriver.derive_to_vec()
}

/// `crypto.getCurves()`: the built-in curves' short names, sorted.
pub(crate) fn get_curves(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    // SAFETY: a null buffer asks only for the count; the second call fills `count` entries.
    let count = unsafe { EC_get_builtin_curves(std::ptr::null_mut(), 0) };
    let mut curves: Vec<BuiltinCurve> = (0..count)
        .map(|_| BuiltinCurve {
            nid: 0,
            comment: std::ptr::null(),
        })
        .collect();
    unsafe { EC_get_builtin_curves(curves.as_mut_ptr(), count) };
    let mut names: Vec<String> = curves
        .iter()
        .filter_map(|curve| {
            // SAFETY: OBJ_nid2sn returns a static name or null.
            let name = unsafe { openssl_sys::OBJ_nid2sn(curve.nid) };
            (!name.is_null()).then(|| {
                unsafe { CStr::from_ptr(name) }
                    .to_string_lossy()
                    .into_owned()
            })
        })
        .collect();
    names.sort_unstable();
    names.dedup();
    super::string_array(c, &names)
}
