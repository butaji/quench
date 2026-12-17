use super::super::crypto_provider_facts::{self, KeyAlgorithm, KeyFamily};
use super::ffi::OBJ_txt2nid;
use super::pqc::import_akp_params;
use super::{KeyError, KeyKind, OwnedKey, RawFormat, curve, secure_bn};
use openssl::{
    bn::{BigNum, BigNumContext},
    ec::{EcGroup, EcKey, EcPoint},
    nid::Nid,
    pkey::{Id, PKey},
};
use std::{cmp::Ordering, ffi::CString};

fn check_pqc_raw(
    descriptor: &KeyAlgorithm,
    data: &[u8],
    format: RawFormat,
) -> Result<(), KeyError> {
    match format {
        RawFormat::Public => check_raw_len(descriptor.raw_public_len, data),
        RawFormat::Private if descriptor.family == KeyFamily::SlhDsa => {
            check_raw_len(slh_dsa_raw_private_len(descriptor.name()), data)
        }
        RawFormat::Private if matches!(descriptor.family, KeyFamily::MlDsa | KeyFamily::MlKem) => {
            Err(KeyError::Unsupported(
                "raw private format is not supported for this key family",
            ))
        }
        RawFormat::Seed if descriptor.family == KeyFamily::SlhDsa => Err(KeyError::Unsupported(
            "raw seed is not supported for this key family",
        )),
        RawFormat::Private
        | RawFormat::Seed => Ok(()),
    }
}

fn check_raw_len(expected_len: Option<usize>, data: &[u8]) -> Result<(), KeyError> {
    if expected_len.is_some_and(|expected| data.len() != expected) {
        return Err(KeyError::InvalidRawKey);
    }
    Ok(())
}

/// The raw SLH-DSA private representation contains four n-byte values. Reject
/// a mismatched parameter set before asking the provider to import it, which
/// can otherwise accept the differently-sized octet string under another
/// algorithm.
/// Raw private key bytes of the SLH-DSA parameter sets, by security level.
const SLH_DSA_128_PRIVATE_BYTES: usize = 64;
const SLH_DSA_192_PRIVATE_BYTES: usize = 96;
const SLH_DSA_256_PRIVATE_BYTES: usize = 128;
/// The coordinates of an elliptic-curve public point: x and y.
const EC_COORDINATES: usize = 2;

fn slh_dsa_raw_private_len(name: &str) -> Option<usize> {
    match name {
        name if name.contains("128") => Some(SLH_DSA_128_PRIVATE_BYTES),
        name if name.contains("192") => Some(SLH_DSA_192_PRIVATE_BYTES),
        name if name.contains("256") => Some(SLH_DSA_256_PRIVATE_BYTES),
        _ => None,
    }
}

fn import_raw_ec_public(
    group: &EcGroup,
    data: &[u8],
    ctx: &mut BigNumContext,
) -> Result<OwnedKey, KeyError> {
    let width = (group.degree() as usize).div_ceil(u8::BITS as usize);
    if data.len() != width + 1 && data.len() != width * EC_COORDINATES + 1 {
        return Err(KeyError::InvalidRawKey);
    }
    let point = EcPoint::from_bytes(group, data, ctx).map_err(|_| KeyError::InvalidRawKey)?;
    let key = EcKey::from_public_key(group, &point)?;
    Ok(OwnedKey::Public(PKey::from_ec_key(key)?))
}

fn import_raw_ec_private(
    group: &EcGroup,
    data: &[u8],
    ctx: &mut BigNumContext,
) -> Result<OwnedKey, KeyError> {
    let mut order = BigNum::new()?;
    group.order(&mut order, ctx)?;
    if data.len() != order.num_bytes() as usize {
        return Err(KeyError::InvalidRawKey);
    }
    let d = secure_bn(data)?;
    if d.num_bits() == 0 || d.ucmp(&order) != Ordering::Less {
        return Err(KeyError::InvalidRawKey);
    }
    let mut point = EcPoint::new(group)?;
    point.mul_generator2(group, &d, ctx)?;
    let key = EcKey::from_private_components(group, &d, &point)?;
    Ok(OwnedKey::Private(PKey::from_ec_key(key)?))
}

fn import_raw_ec(
    data: &[u8],
    format: RawFormat,
    named_curve: Option<&str>,
) -> Result<OwnedKey, KeyError> {
    let name = named_curve.ok_or(KeyError::Unsupported("EC named curve is required"))?;
    let nid = curve(name).unwrap_or_else(|| {
        let name = CString::new(name.split('\0').next().unwrap()).unwrap();
        Nid::from_raw(unsafe { OBJ_txt2nid(name.as_ptr()) })
    });
    if nid == Nid::UNDEF {
        return Err(KeyError::InvalidCurve(name.to_owned()));
    }
    let group =
        EcGroup::from_curve_name(nid).map_err(|_| KeyError::InvalidCurve(name.to_owned()))?;
    let mut ctx = BigNumContext::new()?;
    if format == RawFormat::Public {
        import_raw_ec_public(&group, data, &mut ctx)
    } else {
        import_raw_ec_private(&group, data, &mut ctx)
    }
}

fn import_raw_okp(data: &[u8], format: RawFormat, algorithm: &str) -> Result<OwnedKey, KeyError> {
    let id = match algorithm {
        "ed25519" => Id::ED25519,
        "ed448" => Id::ED448,
        "x25519" => Id::X25519,
        "x448" => Id::X448,
        _ => return Err(KeyError::Unsupported("raw key family")),
    };
    if format == RawFormat::Public {
        Ok(OwnedKey::Public(PKey::public_key_from_raw_bytes(data, id)?))
    } else {
        Ok(OwnedKey::Private(PKey::private_key_from_raw_bytes(
            data, id,
        )?))
    }
}

fn import_pqc_raw(
    descriptor: &KeyAlgorithm,
    algorithm: &str,
    data: &[u8],
    format: RawFormat,
) -> Result<OwnedKey, KeyError> {
    check_pqc_raw(descriptor, data, format)?;
    let (param, kind) = match format {
        RawFormat::Public => (c"pub", KeyKind::Public),
        RawFormat::Private => (c"priv", KeyKind::Private),
        RawFormat::Seed => (c"seed", KeyKind::Private),
    };
    import_akp_params(algorithm, None, Some((param, data)), kind)
}

impl OwnedKey {
    pub fn import_raw(
        kind: KeyKind,
        data: &[u8],
        format: RawFormat,
        algorithm: &str,
        named_curve: Option<&str>,
    ) -> Result<Self, KeyError> {
        if let Some(descriptor) =
            crypto_provider_facts::key_algorithm(algorithm).filter(|algorithm| algorithm.is_pqc())
        {
            return import_pqc_raw(descriptor, algorithm, data, format);
        }
        if format == RawFormat::Seed {
            return Err(KeyError::Unsupported(
                "raw seed is not supported for this key family",
            ));
        }
        if kind == KeyKind::Private && format == RawFormat::Public {
            return Err(KeyError::Unsupported(
                "public material cannot initialize private key",
            ));
        }
        let key = if algorithm == "ec" {
            import_raw_ec(data, format, named_curve)?
        } else {
            import_raw_okp(data, format, algorithm)?
        };
        if kind == KeyKind::Public {
            key.to_public()
        } else {
            Ok(key)
        }
    }
}
