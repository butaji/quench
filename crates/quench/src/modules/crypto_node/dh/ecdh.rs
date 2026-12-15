//! `ECDH`: an elliptic-curve key agreement party, its key setters and its prototype.

use crate::modules::crypto_node::errors::OpenSslResult;
use super::*;
use crate::host::shared_vm::marked_operation;
use crate::modules::crypto_node::{
    Members, Native, attach, binary_like, define_methods, string_argument, with_variant,
};
use openssl::bn::BigNumRef;
use openssl::ec::{EcGroup, EcKey, EcPoint, PointConversionForm};
use openssl::nid::Nid;
use openssl::pkey::Private;

/// An ECDH party: its curve and, once generated or set, its key.
pub(crate) struct Ecdh {
    group: EcGroup,
    key: Option<EcKey<Private>>,
}

pub(super) fn curve_group(name: &str) -> Option<EcGroup> {
    let name = std::ffi::CString::new(name).ok()?;
    // SAFETY: OBJ_sn2nid reads a NUL-terminated name.
    let nid = unsafe { openssl_sys::OBJ_sn2nid(name.as_ptr()) };
    if nid == openssl_sys::NID_undef {
        return None;
    }
    let _errors = crate::modules::crypto_provider_facts::ErrorScope::new();
    EcGroup::from_curve_name(Nid::from_raw(nid)).ok()
}

/// `new ECDH(curve)`.
pub(crate) fn ecdh_constructor(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    if let Some(instance) = construct_if_called(c, this, Class::Ecdh, args)? {
        return Ok(instance);
    }
    let curve = arg(c, args, 0);
    let name = string_argument(c, curve, "curve")?;
    let Some(group) = curve_group(&name) else {
        return Err(errors::throw(c, CryptoError::InvalidCurve));
    };
    attach(c, this, Native::Ecdh(Ecdh { group, key: None }))?;
    Ok(c.undefined())
}

pub(super) fn ecdh<R>(
    c: &mut Context<'_>,
    this: RootId,
    f: impl FnOnce(&mut Ecdh) -> R,
) -> Result<R, RootedError> {
    with_variant(c, this, |native| match native {
        Native::Ecdh(state) => Some(f(state)),
        Native::Cipher(..)
        | Native::Signer(..)
        | Native::Key(..)
        | Native::DiffieHellman(..)
        | Native::Certificate(..)
        | Native::CryptoKey(..) => None,
    })
}

pub(super) fn public_point(group: &EcGroup, bytes: &[u8]) -> Option<EcPoint> {
    let mut context = BigNumContext::new().ok()?;
    let _errors = crate::modules::crypto_provider_facts::ErrorScope::new();
    EcPoint::from_bytes(group, bytes, &mut context).ok()
}

/// The encodings of a point that `getPublicKey`/`convertKey` accept.
pub(super) fn point_format(
    c: &mut Context<'_>,
    format: RootId,
) -> Result<PointConversionForm, RootedError> {
    if !c.truthy_rooted(format)? {
        return Ok(PointConversionForm::UNCOMPRESSED);
    }
    let text = c.to_string(format)?;
    match text.as_str() {
        "compressed" => Ok(PointConversionForm::COMPRESSED),
        "hybrid" => Ok(PointConversionForm::HYBRID),
        "uncompressed" => Ok(PointConversionForm::UNCOMPRESSED),
        _ => Err(errors::throw(c, CryptoError::EcdhInvalidFormat(text))),
    }
}

/// `ecdh.generateKeys([encoding[, format]])`.
pub(crate) fn ecdh_generate_keys(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let generated = ecdh(c, this, |state| {
        EcKey::generate(&state.group).map(|key| state.key = Some(key))
    })?;
    generated.ossl(c)?;
    ecdh_get_public_key(c, this, args)
}

/// `ecdh.getPublicKey([encoding[, format]])`.
pub(crate) fn ecdh_get_public_key(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (encoding, format) = (arg(c, args, 0), arg(c, args, 1));
    let form = point_format(c, format)?;
    let bytes = ecdh(c, this, |state| {
        let key = state.key.as_ref()?;
        let mut context = BigNumContext::new().ok()?;
        key.public_key()
            .to_bytes(&state.group, form, &mut context)
            .ok()
    })?;
    match bytes {
        Some(bytes) => encode_output(c, bytes, encoding),
        None => Err(errors::throw(
            c,
            CryptoError::OperationFailed("Failed to get ECDH public key"),
        )),
    }
}

/// `ecdh.getPrivateKey([encoding])`.
pub(crate) fn ecdh_get_private_key(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let encoding = arg(c, args, 0);
    let bytes = ecdh(c, this, |state| {
        let key = state.key.as_ref()?;
        let width = state.group.degree().div_ceil(u8::BITS) as i32;
        key.private_key().to_vec_padded(width).ok()
    })?;
    match bytes {
        Some(bytes) => encode_output(c, bytes, encoding),
        None => Err(errors::throw(
            c,
            CryptoError::OperationFailed("Failed to get ECDH private key"),
        )),
    }
}

/// `ecdh.setPrivateKey(privateKey[, encoding])`: the public key follows from it.
pub(crate) fn ecdh_set_private_key(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (key, encoding) = (arg(c, args, 0), arg(c, args, 1));
    let bytes = binary_like(c, key, "key", encoding)?;
    let set = ecdh(c, this, |state| {
        let _errors = crate::modules::crypto_provider_facts::ErrorScope::new();
        let private = BigNum::from_slice(&bytes).ok()?;
        let mut context = BigNumContext::new().ok()?;
        let mut order = BigNum::new().ok()?;
        state.group.order(&mut order, &mut context).ok()?;
        if private.num_bits() == 0 || private >= order {
            return None;
        }
        let mut public = EcPoint::new(&state.group).ok()?;
        public
            .mul_generator2(&state.group, &private, &mut context)
            .ok()?;
        let key = EcKey::from_private_components(&state.group, &private, &public).ok()?;
        key.check_key().ok()?;
        state.key = Some(key);
        Some(())
    })?;
    if set.is_none() {
        return Err(errors::throw(
            c,
            CryptoError::InvalidKeyType("Private key is not valid for specified curve."),
        ));
    }
    Ok(this)
}

/// `ecdh.setPublicKey(publicKey[, encoding])` (deprecated): replace the public half.
pub(crate) fn ecdh_set_public_key(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (key, encoding) = (arg(c, args, 0), arg(c, args, 1));
    let bytes = binary_like(c, key, "key", encoding)?;
    let set = ecdh(c, this, |state| {
        let point = public_point(&state.group, &bytes)?;
        let key = match &state.key {
            Some(key) => {
                EcKey::from_private_components(&state.group, key.private_key(), &point).ok()?
            }
            None => {
                let zero = BigNum::new().ok()?;
                EcKey::from_private_components(&state.group, &zero, &point).ok()?
            }
        };
        state.key = Some(key);
        Some(())
    })?;
    if set.is_none() {
        return Err(errors::throw(
            c,
            CryptoError::OperationFailed("Failed to convert Buffer to EC_POINT"),
        ));
    }
    Ok(this)
}

/// The shared secret of an EC private key and a peer's encoded point.
fn ec_secret(group: &EcGroup, private: &BigNumRef, peer: &[u8]) -> Option<Vec<u8>> {
    let point = public_point(group, peer)?;
    let mut context = BigNumContext::new().ok()?;
    let mut product = EcPoint::new(group).ok()?;
    product.mul2(group, &point, private, &mut context).ok()?;
    let (mut x, mut y) = (BigNum::new().ok()?, BigNum::new().ok()?);
    product
        .affine_coordinates(group, &mut x, &mut y, &mut context)
        .ok()?;
    x.to_vec_padded(group.degree().div_ceil(u8::BITS) as i32)
        .ok()
}

/// The secret this party derives with a peer's encoded point, if it has a key.
pub(super) fn ecdh_secret(state: &Ecdh, peer: &[u8]) -> Option<Vec<u8>> {
    let key = state.key.as_ref()?;
    ec_secret(&state.group, key.private_key(), peer)
}

/// The `ECDH` class: its prototype methods, then `convertKey` on the constructor.
pub(super) fn build_ecdh(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let ecdh = c.host_constructor_named(
        crate::host::shared_vm::operation!("cryptoEcdhConstructor"),
        "ECDH",
    )?;
    let prototype = get(c, ecdh, "prototype")?;
    define_key_methods(c, prototype)?;
    define_key_pair_methods(c, prototype)?;
    define_methods(
        c,
        ecdh,
        &[(
            "convertKey",
            crate::host::shared_vm::marked_operation!("cryptoEcdhConvertKey"),
        )],
        Members::Assigned,
    )?;
    Ok(ecdh)
}

/// The prototype methods that compute a secret and set the key halves.
fn define_key_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    define_named_methods(
        c,
        prototype,
        &[
            (
                "computeSecret",
                marked_operation!("cryptoEcdhComputeSecret"),
                "dhComputeSecret",
            ),
            (
                "setPrivateKey",
                marked_operation!("cryptoEcdhSetPrivateKey"),
                "setPrivateKey",
            ),
            (
                "setPublicKey",
                marked_operation!("cryptoEcdhSetPublicKey"),
                "setPublicKey",
            ),
        ],
    )
}

/// The prototype methods that read or generate the key pair.
fn define_key_pair_methods(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    define_named_methods(
        c,
        prototype,
        &[
            (
                "getPrivateKey",
                marked_operation!("cryptoEcdhGetPrivateKey"),
                "dhGetPrivateKey",
            ),
            (
                "generateKeys",
                marked_operation!("cryptoEcdhGenerateKeys"),
                "generateKeys",
            ),
            (
                "getPublicKey",
                marked_operation!("cryptoEcdhGetPublicKey"),
                "getPublicKey",
            ),
        ],
    )
}
