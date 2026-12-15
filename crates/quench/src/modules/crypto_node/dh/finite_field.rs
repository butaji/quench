//! Finite-field Diffie-Hellman: the `DiffieHellman` and `DiffieHellmanGroup` parties, their
//! parameters and their prototype methods.

use super::*;
use crate::host::shared_vm::marked_operation;
use crate::modules::crypto_node::{
    Members, Native, attach, binary_like, buffer_bytes, define_methods, string_argument,
    string_bytes, with_variant,
};
use crate::modules::event_target_shared_vm::{Attrs, Key};
use crate::modules::host_members::define_data;
use crate::modules::js::is_string;

/// A DiffieHellman party: the group, and its key once generated or set.
pub(crate) struct DiffieHellman {
    prime: BigNum,
    generator: BigNum,
    public: Option<BigNum>,
    private: Option<BigNum>,
    verify_error: i32,
}

impl DiffieHellman {
    pub(super) fn new(
        prime: BigNum,
        generator: BigNum,
    ) -> Result<Self, openssl::error::ErrorStack> {
        let check = openssl::dh::Dh::from_pqg(prime.to_owned()?, None, generator.to_owned()?)?;
        let mut codes: c_int = 0;
        // SAFETY: DH_check reads the parameters of a live DH and writes its flags to `codes`.
        unsafe { openssl_sys::DH_check(foreign_types::ForeignType::as_ptr(&check), &mut codes) };
        Ok(Self {
            prime,
            generator,
            public: None,
            private: None,
            verify_error: codes,
        })
    }

    fn generate(&mut self) -> Result<(), openssl::error::ErrorStack> {
        let mut context = BigNumContext::new()?;
        if self.private.is_none() {
            let parameters = openssl::dh::Dh::from_pqg(
                self.prime.to_owned()?,
                None,
                self.generator.to_owned()?,
            )?;
            let key = parameters.generate_key()?;
            self.private = Some(key.private_key().to_owned()?);
        }
        let mut public = BigNum::new()?;
        if let Some(private) = &self.private {
            public.mod_exp(&self.generator, private, &self.prime, &mut context)?;
        }
        self.public = Some(public);
        Ok(())
    }

    fn width(&self) -> i32 {
        self.prime.num_bytes()
    }
}

fn dh_group(name: &str) -> Option<BigNum> {
    let known = matches!(
        name,
        "modp1" | "modp2" | "modp5" | "modp14" | "modp15" | "modp16" | "modp17" | "modp18"
    );
    known
        .then(|| crate::modules::crypto_asymmetric_generate::standard_group(name).ok())
        .flatten()
}

/// A `sizeOrKey`/`generator` argument's bytes (a string under `encoding`).
pub(super) fn group_bytes(
    c: &mut Context<'_>,
    value: RootId,
    encoding: RootId,
) -> Result<Vec<u8>, RootedError> {
    if is_string(c, value) {
        return string_bytes(c, value, encoding);
    }
    Ok(buffer_bytes(c, value).unwrap_or_default())
}

pub(super) fn number_or_bytes(c: &mut Context<'_>, value: RootId) -> Result<bool, RootedError> {
    Ok(c.rooted_value(value)
        .and_then(|value| value.as_number())
        .is_some()
        || is_string(c, value)
        || buffer_bytes(c, value).is_some())
}

pub(super) const GROUP_ARGUMENT_TYPES: &str =
    "one of type number or string or an instance of ArrayBuffer, Buffer, TypedArray, or DataView";

pub(super) fn install_diffie_hellman(
    c: &mut Context<'_>,
    this: RootId,
    state: DiffieHellman,
) -> Outcome {
    let verify_error = c.number(f64::from(state.verify_error));
    attach(c, this, Native::DiffieHellman(state))?;
    let key = c.string_rooted("verifyError");
    define_data(c, this, &[(Key::Rooted(key), verify_error)], Attrs::ENUMERABLE)?;
    Ok(c.undefined())
}

/// `new DiffieHellmanGroup(name)`.
pub(crate) fn diffie_hellman_group_constructor(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Outcome {
    if let Some(instance) = construct_if_called(c, this, Class::DiffieHellmanGroup, args)? {
        return Ok(instance);
    }
    let name = arg(c, args, 0);
    let name = string_argument(c, name, "name")?;
    let Some(prime) = dh_group(&name) else {
        return Err(errors::throw(c, CryptoError::UnknownDhGroup));
    };
    let generator =
        BigNum::from_u32(DEFAULT_GENERATOR).map_err(|stack| errors::openssl(c, stack))?;
    let state = DiffieHellman::new(prime, generator).map_err(|stack| errors::openssl(c, stack))?;
    install_diffie_hellman(c, this, state)
}

pub(super) fn dh<R>(
    c: &mut Context<'_>,
    this: RootId,
    f: impl FnOnce(&mut DiffieHellman) -> R,
) -> Result<R, RootedError> {
    with_variant(c, this, |native| match native {
        Native::DiffieHellman(state) => Some(f(state)),
        Native::Cipher(..)
        | Native::Signer(..)
        | Native::Key(..)
        | Native::Ecdh(..)
        | Native::Certificate(..)
        | Native::CryptoKey(..) => None,
    })
}

/// `dh.generateKeys([encoding])`.
pub(crate) fn dh_generate_keys(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    dh(c, this, DiffieHellman::generate)?.map_err(|stack| errors::openssl(c, stack))?;
    dh_get_public_key(c, this, args)
}

/// The values a DiffieHellman party reads back.
#[derive(Clone, Copy)]
enum Field {
    Prime,
    Generator,
    PublicKey,
    PrivateKey,
}

impl Field {
    fn value(self, state: &DiffieHellman) -> Option<&BigNum> {
        match self {
            Self::Prime => Some(&state.prime),
            Self::Generator => Some(&state.generator),
            Self::PublicKey => state.public.as_ref(),
            Self::PrivateKey => state.private.as_ref(),
        }
    }

    /// The error a missing key reports.
    fn missing(self) -> &'static str {
        match self {
            Self::PublicKey => "No public key - did you forget to generate one?",
            Self::Prime
            | Self::Generator
            | Self::PrivateKey => "No private key - did you forget to generate one?",
        }
    }
}

fn dh_field(c: &mut Context<'_>, this: RootId, args: &[RootId], field: Field) -> Outcome {
    let encoding = arg(c, args, 0);
    match dh(c, this, |state| {
        field.value(state).map(|value| value.to_vec())
    })? {
        Some(bytes) => encode_output(c, bytes, encoding),
        None => Err(errors::throw(
            c,
            CryptoError::InvalidStateMessage(field.missing()),
        )),
    }
}

/// `dh.getPrime([encoding])`.
pub(crate) fn dh_get_prime(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    dh_field(c, this, args, Field::Prime)
}

/// `dh.getGenerator([encoding])`.
pub(crate) fn dh_get_generator(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    dh_field(c, this, args, Field::Generator)
}

/// `dh.getPublicKey([encoding])`.
pub(crate) fn dh_get_public_key(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    dh_field(c, this, args, Field::PublicKey)
}

/// `dh.getPrivateKey([encoding])`.
pub(crate) fn dh_get_private_key(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    dh_field(c, this, args, Field::PrivateKey)
}

fn dh_set(c: &mut Context<'_>, this: RootId, args: &[RootId], private: bool) -> Outcome {
    let (key, encoding) = (arg(c, args, 0), arg(c, args, 1));
    let bytes = binary_like(c, key, "key", encoding)?;
    let value = BigNum::from_slice(&bytes).map_err(|stack| errors::openssl(c, stack))?;
    dh(c, this, |state| {
        if private {
            state.private = Some(value)
        } else {
            state.public = Some(value)
        }
    })?;
    Ok(this)
}

/// `dh.setPublicKey(publicKey[, encoding])`.
pub(crate) fn dh_set_public_key(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    dh_set(c, this, args, false)
}

/// `dh.setPrivateKey(privateKey[, encoding])`.
pub(crate) fn dh_set_private_key(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    dh_set(c, this, args, true)
}

/// Why a peer's public value is unusable, as `DH_check_pub_key` reports it.
pub(super) enum PeerError {
    TooSmall,
    TooLarge,
    Invalid,
}

/// `s = peer^private mod p`, checked against the group's range; `None` without a private key.
pub(super) fn dh_secret(state: &DiffieHellman, peer: &[u8]) -> Result<Option<Vec<u8>>, PeerError> {
    let Some(private) = &state.private else {
        return Ok(None);
    };
    let peer = BigNum::from_slice(peer).map_err(|_| PeerError::Invalid)?;
    let one = BigNum::from_u32(1).map_err(|_| PeerError::Invalid)?;
    let mut limit = BigNum::new().map_err(|_| PeerError::Invalid)?;
    limit
        .checked_sub(&state.prime, &one)
        .map_err(|_| PeerError::Invalid)?;
    if peer <= one {
        return Err(PeerError::TooSmall);
    }
    if peer >= limit {
        return Err(PeerError::TooLarge);
    }
    let mut context = BigNumContext::new().map_err(|_| PeerError::Invalid)?;
    let mut secret = BigNum::new().map_err(|_| PeerError::Invalid)?;
    secret
        .mod_exp(&peer, private, &state.prime, &mut context)
        .map_err(|_| PeerError::Invalid)?;
    secret
        .to_vec_padded(state.width())
        .map(Some)
        .map_err(|_| PeerError::Invalid)
}

/// The methods `DiffieHellman` and `DiffieHellmanGroup` share: `(member, operation, name)`.
pub(super) fn shared_methods() -> [(&'static str, MarkedOperation, &'static str); 6] {
    [
        (
            "generateKeys",
            marked_operation!("cryptoDhGenerateKeys"),
            "dhGenerateKeys",
        ),
        (
            "computeSecret",
            marked_operation!("cryptoDhComputeSecret"),
            "dhComputeSecret",
        ),
        (
            "getPrime",
            marked_operation!("cryptoDhGetPrime"),
            "dhGetPrime",
        ),
        (
            "getGenerator",
            marked_operation!("cryptoDhGetGenerator"),
            "dhGetGenerator",
        ),
        (
            "getPublicKey",
            marked_operation!("cryptoDhGetPublicKey"),
            "dhGetPublicKey",
        ),
        (
            "getPrivateKey",
            marked_operation!("cryptoDhGetPrivateKey"),
            "dhGetPrivateKey",
        ),
    ]
}

/// The `DiffieHellman` class: the shared methods, then `setPublicKey` and `setPrivateKey`.
pub(super) fn build_diffie_hellman(
    c: &mut Context<'_>,
    shared: &[(&str, MarkedOperation, &str)],
) -> Result<RootId, RootedError> {
    let diffie_hellman = c.host_constructor_named(
        crate::host::shared_vm::operation!("cryptoDiffieHellmanConstructor"),
        "DiffieHellman",
    )?;
    let prototype = get(c, diffie_hellman, "prototype")?;
    define_named_methods(c, prototype, shared)?;
    define_methods(
        c,
        prototype,
        &[
            (
                "setPublicKey",
                crate::host::shared_vm::marked_operation!("cryptoDhSetPublicKey"),
            ),
            (
                "setPrivateKey",
                crate::host::shared_vm::marked_operation!("cryptoDhSetPrivateKey"),
            ),
        ],
        Members::Assigned,
    )?;
    Ok(diffie_hellman)
}

/// The `DiffieHellmanGroup` class: the shared methods.
pub(super) fn build_diffie_hellman_group(
    c: &mut Context<'_>,
    shared: &[(&str, MarkedOperation, &str)],
) -> Result<RootId, RootedError> {
    let group = c.host_constructor_named(
        crate::host::shared_vm::operation!("cryptoDiffieHellmanGroupConstructor"),
        "DiffieHellmanGroup",
    )?;
    let prototype = get(c, group, "prototype")?;
    define_named_methods(c, prototype, shared)?;
    Ok(group)
}
