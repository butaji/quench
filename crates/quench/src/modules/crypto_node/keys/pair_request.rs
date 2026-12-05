//! Key pair requests: the `generateKeyPair` options, validated into a request.

use super::encoding::{KeyEncoding, parse_key_encoding};
use crate::modules::crypto_node::errors::CryptoError;
use crate::modules::crypto_node::{
    accepts, buffer_bytes, errors, integer_argument, is_view, object_argument, option,
    string_argument,
};
use crate::modules::js::{Context, get, is_nullish, is_undefined};
use quench_runtime::{RootId, RootedError};

/// The RSA public exponent Node generates with by default (F4).
const DEFAULT_PUBLIC_EXPONENT: f64 = 65_537.0;

/// The DH generator Node uses when none is given.
const DH_DEFAULT_GENERATOR: f64 = 2.0;

/// The `publicKeyEncoding`/`privateKeyEncoding` of a key pair request.
pub(super) struct PairEncoding {
    pub(super) public: Option<KeyEncoding>,
    pub(super) private: Option<KeyEncoding>,
}

pub(super) fn pair_encoding(
    c: &mut Context<'_>,
    key_type: &str,
    options: RootId,
) -> Result<PairEncoding, RootedError> {
    let mut halves = [None, None];
    for (index, (name, public)) in [("publicKeyEncoding", true), ("privateKeyEncoding", false)]
        .into_iter()
        .enumerate()
    {
        let value = option(c, options, name)?;
        if is_nullish(c, value) {
            continue;
        }
        if !c.is_object_rooted(value)? {
            return Err(errors::invalid_value(
                c,
                value,
                &format!("options.{name}"),
                "is invalid",
            ));
        }
        halves[index] = Some(parse_key_encoding(
            c,
            value,
            Some(key_type),
            Some(public),
            Some(name),
        )?);
    }
    let [public, private] = halves;
    Ok(PairEncoding { public, private })
}

/// A validated key pair request.
pub(super) enum PairRequest {
    Rsa {
        bits: u32,
        exponent: u32,
        pss: Option<(Option<String>, Option<String>, Option<u32>)>,
    },
    Dsa {
        bits: u32,
        divisor_bits: Option<u32>,
    },
    Ec {
        curve: String,
        explicit: bool,
    },
    Named(&'static str),
    Dh {
        group: Option<String>,
        prime: Option<Vec<u8>>,
        bits: Option<u32>,
        generator: u32,
    },
}

fn optional_string(
    c: &mut Context<'_>,
    options: RootId,
    name: &str,
) -> Result<Option<String>, RootedError> {
    let value = get(c, options, name)?;
    if is_undefined(c, value) {
        return Ok(None);
    }
    string_argument(c, value, &format!("options.{name}")).map(Some)
}

fn incompatible_pair(c: &mut Context<'_>, first: &str, second: &str) -> RootedError {
    let message =
        format!("Option \"{first}\" cannot be used in combination with option \"{second}\"");
    errors::throw(c, CryptoError::IncompatibleOptionPair(message))
}

/// A validated key pair request for `type`, with its options read as Node's `generateKeyPair` does.
pub(super) fn pair_request(
    c: &mut Context<'_>,
    key_type: &str,
    options: RootId,
) -> Result<PairRequest, RootedError> {
    match key_type {
        "rsa" | "rsa-pss" => rsa_request(c, key_type == "rsa-pss", options),
        "dsa" => dsa_request(c, options),
        "ec" => ec_request(c, options),
        "ed25519" => Ok(PairRequest::Named("ED25519")),
        "ed448" => Ok(PairRequest::Named("ED448")),
        "x25519" => Ok(PairRequest::Named("X25519")),
        "x448" => Ok(PairRequest::Named("X448")),
        "dh" => dh_request(c, options),
        _ => {
            let value = c.string_rooted(key_type);
            Err(errors::invalid_value(
                c,
                value,
                "type",
                "must be a supported key type",
            ))
        }
    }
}

/// An `rsa` or `rsa-pss` request: the modulus, the public exponent and, for PSS, the PSS options.
fn rsa_request(
    c: &mut Context<'_>,
    pss_key: bool,
    options: RootId,
) -> Result<PairRequest, RootedError> {
    let uint32 = u32::MAX as f64;
    object_argument(c, options, "options")?;
    let modulus = get(c, options, "modulusLength")?;
    let bits = integer_argument(c, modulus, "options.modulusLength", 0.0, uint32)? as u32;
    let exponent = get(c, options, "publicExponent")?;
    let exponent = if is_nullish(c, exponent) {
        DEFAULT_PUBLIC_EXPONENT
    } else {
        integer_argument(c, exponent, "options.publicExponent", 0.0, uint32)?
    } as u32;
    let pss = if pss_key {
        Some(pss_options(c, options)?)
    } else {
        None
    };
    Ok(PairRequest::Rsa {
        bits,
        exponent,
        pss,
    })
}

/// The PSS options of an `rsa-pss` request: the salt length, and the two digests by name.
fn pss_options(
    c: &mut Context<'_>,
    options: RootId,
) -> Result<(Option<String>, Option<String>, Option<u32>), RootedError> {
    let int32 = i32::MAX as f64;
    let salt = get(c, options, "saltLength")?;
    let salt = if is_undefined(c, salt) {
        None
    } else {
        Some(integer_argument(c, salt, "options.saltLength", 0.0, int32)? as u32)
    };
    let hash = match optional_string(c, options, "hashAlgorithm")? {
        Some(hash) => Some(hash),
        None => optional_string(c, options, "hash")?,
    };
    let mgf1 = match optional_string(c, options, "mgf1HashAlgorithm")? {
        Some(hash) => Some(hash),
        None => optional_string(c, options, "mgf1Hash")?,
    };
    Ok((hash, mgf1, salt))
}

/// A `dsa` request: the modulus and the optional divisor length.
fn dsa_request(c: &mut Context<'_>, options: RootId) -> Result<PairRequest, RootedError> {
    let uint32 = u32::MAX as f64;
    let int32 = i32::MAX as f64;
    object_argument(c, options, "options")?;
    let modulus = get(c, options, "modulusLength")?;
    let bits = integer_argument(c, modulus, "options.modulusLength", 0.0, uint32)? as u32;
    let divisor = get(c, options, "divisorLength")?;
    let divisor_bits = if is_nullish(c, divisor) {
        None
    } else {
        Some(integer_argument(c, divisor, "options.divisorLength", 0.0, int32)? as u32)
    };
    Ok(PairRequest::Dsa { bits, divisor_bits })
}

/// An `ec` request: the named curve and whether its parameters are written out explicitly.
fn ec_request(c: &mut Context<'_>, options: RootId) -> Result<PairRequest, RootedError> {
    object_argument(c, options, "options")?;
    let curve = get(c, options, "namedCurve")?;
    let curve = string_argument(c, curve, "options.namedCurve")?;
    let encoding = get(c, options, "paramEncoding")?;
    let explicit = match c.string_text(encoding)?.as_deref() {
        _ if is_nullish(c, encoding) => false,
        Some("named") => false,
        Some("explicit") => true,
        _ => {
            return Err(errors::invalid_value(
                c,
                encoding,
                "options.paramEncoding",
                "is invalid",
            ));
        }
    };
    Ok(PairRequest::Ec { curve, explicit })
}

/// A `dh` request: a well-known group, or else a prime or a prime length, with a generator.
fn dh_request(c: &mut Context<'_>, options: RootId) -> Result<PairRequest, RootedError> {
    object_argument(c, options, "options")?;
    let group = get(c, options, "group")?;
    let prime = get(c, options, "prime")?;
    let prime_length = get(c, options, "primeLength")?;
    let generator = get(c, options, "generator")?;
    if is_nullish(c, group) {
        dh_prime_request(c, prime, prime_length, generator)
    } else {
        let others = [
            ("prime", prime),
            ("primeLength", prime_length),
            ("generator", generator),
        ];
        dh_group_request(c, group, others)
    }
}

/// A `dh` request naming a well-known group: the other DH options must be absent.
fn dh_group_request(
    c: &mut Context<'_>,
    group: RootId,
    others: [(&'static str, RootId); 3],
) -> Result<PairRequest, RootedError> {
    for (name, value) in others {
        if !is_nullish(c, value) {
            return Err(incompatible_pair(c, "group", name));
        }
    }
    let group = string_argument(c, group, "options.group")?;
    Ok(PairRequest::Dh {
        group: Some(group),
        prime: None,
        bits: None,
        generator: DH_DEFAULT_GENERATOR as u32,
    })
}

/// A `dh` request by prime or by prime length, with its generator (default 2).
/// The prime of a DH request: a prime's bytes, or a prime length in bits.
fn dh_prime_source(
    c: &mut Context<'_>,
    prime: RootId,
    prime_length: RootId,
) -> Result<(Option<Vec<u8>>, Option<u32>), RootedError> {
    let int32 = i32::MAX as f64;
    let (prime_bytes, bits) = if !is_nullish(c, prime) {
        if !is_nullish(c, prime_length) {
            return Err(incompatible_pair(c, "prime", "primeLength"));
        }
        if !is_view(c, prime)? {
            return Err(errors::invalid_type(
                c,
                prime,
                "options.prime",
                accepts::VIEW,
            ));
        }
        (buffer_bytes(c, prime), None)
    } else if !is_nullish(c, prime_length) {
        let length = integer_argument(c, prime_length, "options.primeLength", 0.0, int32)?;
        (None, Some(length as u32))
    } else {
        return Err(errors::throw(
            c,
            CryptoError::MissingOption("At least one of the group, prime, or primeLength options"),
        ));
    };
    Ok((prime_bytes, bits))
}

fn dh_prime_request(
    c: &mut Context<'_>,
    prime: RootId,
    prime_length: RootId,
    generator: RootId,
) -> Result<PairRequest, RootedError> {
    let (prime_bytes, bits) = dh_prime_source(c, prime, prime_length)?;
    let int32 = i32::MAX as f64;
    let generator = if is_nullish(c, generator) {
        DH_DEFAULT_GENERATOR
    } else {
        integer_argument(c, generator, "options.generator", 0.0, int32)?
    };
    Ok(PairRequest::Dh {
        group: None,
        prime: prime_bytes,
        bits,
        generator: generator as u32,
    })
}
