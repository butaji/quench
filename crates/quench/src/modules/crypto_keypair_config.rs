//! Projects the native constructor ABI after unchanged SDK policy validation.
use super::{
    crypto_asymmetric::Format,
    crypto_digest::Digest,
    crypto_keypair_request::{
        DhOwned, EncodingOptions, Family, OutputEncoding, Parameters, PssParameters, Request,
    },
    crypto_secret_material::Material,
};
use crate::modules::js::{Context, is_nullish};
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_plain_coded};
use quench_runtime::{RootId, RootedError};
use std::sync::Arc;

/// The key-pair constructor's argument positions: `mode`, then each family's parameters, then the
/// encoding fields, whose first position depends on the family.
mod abi {
    /// The `mode` argument's WebCrypto value.
    pub(super) const WEBCRYPTO_MODE: u32 = 2;
    /// The RSA `variant` argument's RSA-PSS value.
    pub(super) const RSA_PSS_VARIANT: u32 = 1;
    /// The generator of the standard DH groups, and of a DH group given by its prime.
    pub(super) const STANDARD_GROUP_GENERATOR: u32 = 2;
    /// OpenSSL's point conversion forms, as `exportECPublicRaw` names them.
    pub(super) const POINT_CONVERSION_COMPRESSED: u32 = 2;
    pub(super) const POINT_CONVERSION_UNCOMPRESSED: u32 = 4;
    pub(super) const RSA_BITS: usize = 2;
    pub(super) const RSA_EXPONENT: usize = 3;
    pub(super) const PSS_DIGEST: usize = 4;
    pub(super) const PSS_MGF1: usize = 5;
    pub(super) const PSS_SALT: usize = 6;
    /// The first encoding argument after an RSA, RSA-PSS, EC, DSA, named or DH family's parameters.
    pub(super) const RSA_FIELDS: usize = 4;
    pub(super) const RSA_PSS_FIELDS: usize = 7;
    pub(super) const EC_EXPLICIT: usize = 2;
    pub(super) const EC_FIELDS: usize = 3;
    pub(super) const DSA_DIVISOR: usize = 2;
    pub(super) const DSA_FIELDS: usize = 3;
    pub(super) const DH_GENERATOR: usize = 2;
    pub(super) const DH_GROUP_FIELDS: usize = 2;
    pub(super) const DH_PRIME_FIELDS: usize = 3;
    pub(super) const NAMED_FIELDS: usize = 2;
    /// The encoding fields after the first, by position.
    pub(super) const PUBLIC_KIND: usize = 1;
    pub(super) const PRIVATE_FORMAT: usize = 2;
    pub(super) const PRIVATE_KIND: usize = 3;
    pub(super) const CIPHER: usize = 4;
    pub(super) const PASSPHRASE: usize = 5;
}
use abi::{
    CIPHER, DH_GENERATOR, DH_GROUP_FIELDS, DH_PRIME_FIELDS, DSA_DIVISOR, DSA_FIELDS, EC_EXPLICIT,
    EC_FIELDS, NAMED_FIELDS, PASSPHRASE, POINT_CONVERSION_COMPRESSED,
    POINT_CONVERSION_UNCOMPRESSED, PRIVATE_FORMAT, PRIVATE_KIND, PSS_DIGEST, PSS_MGF1, PSS_SALT,
    PUBLIC_KIND, RSA_BITS, RSA_EXPONENT, RSA_FIELDS, RSA_PSS_FIELDS, RSA_PSS_VARIANT,
    STANDARD_GROUP_GENERATOR, WEBCRYPTO_MODE,
};
fn number(c: &mut Context<'_>, value: RootId) -> Result<u32, RootedError> {
    Ok(c.to_number(value)? as u32)
}
fn string(c: &mut Context<'_>, value: RootId) -> Result<String, RootedError> {
    c.string_text(value)?.ok_or_else(|| {
        throw_plain_coded(
            c,
            ErrorClass::TypeError,
            crate::modules::codes::INVALID_ARG_TYPE,
            "Expected native key generation string",
        )
    })
}

fn digest(
    c: &mut Context<'_>,
    value: RootId,
    mgf: bool,
) -> Result<Option<Arc<Digest>>, RootedError> {
    if is_nullish(c, value) {
        return Ok(None);
    }
    let name = string(c, value)?;
    Digest::from_sdk_name(&name)
        .map(Arc::new)
        .map(Some)
        .map_err(|_| {
            throw_plain_coded(
                c,
                ErrorClass::TypeError,
                crate::modules::codes::CRYPTO_INVALID_DIGEST,
                &format!(
                    "Invalid {}digest: {}",
                    if mgf { "MGF1 " } else { "" },
                    super::crypto_strings::null_terminated_prefix(&name)
                ),
            )
        })
}
fn enc(
    c: &mut Context<'_>,
    format: RootId,
    kind: RootId,
) -> Result<Option<OutputEncoding>, RootedError> {
    if is_nullish(c, format) {
        return Ok(None);
    }
    use super::crypto_key_layout::{Encoding as NativeEncoding, Format as NativeFormat};
    let format = match NativeFormat::from_native(number(c, format)?) {
        Some(NativeFormat::Der) => Format::Der,
        Some(NativeFormat::Pem) => Format::Pem,
        Some(NativeFormat::Jwk) => return Ok(Some(OutputEncoding::Jwk)),
        Some(NativeFormat::RawPublic) => return raw_public_encoding(c, kind).map(Some),
        Some(NativeFormat::RawPrivate) => return Ok(Some(OutputEncoding::RawPrivate)),
        Some(NativeFormat::RawSeed) => return Ok(Some(OutputEncoding::RawSeed)),
        _ => {
            return Err(throw_plain_coded(
                c,
                ErrorClass::TypeError,
                crate::modules::codes::INVALID_ARG_VALUE,
                "Unsupported native output format",
            ));
        }
    };
    let kind = NativeEncoding::from_native(number(c, kind)?)
        .ok_or_else(|| {
            throw_plain_coded(
                c,
                ErrorClass::TypeError,
                crate::modules::codes::INVALID_ARG_VALUE,
                "Unsupported native output encoding",
            )
        })?
        .provider();
    Ok(Some(OutputEncoding::Bytes(format, kind)))
}

fn raw_public_encoding(c: &mut Context<'_>, kind: RootId) -> Result<OutputEncoding, RootedError> {
    let compressed = match number(c, kind)? {
        POINT_CONVERSION_COMPRESSED => true,
        POINT_CONVERSION_UNCOMPRESSED => false,
        _ => {
            return Err(throw_plain_coded(
                c,
                ErrorClass::TypeError,
                crate::modules::codes::INVALID_ARG_VALUE,
                "Unsupported raw public point conversion",
            ));
        }
    };
    Ok(OutputEncoding::RawPublic { compressed })
}

fn encoding_options(
    c: &mut Context<'_>,
    mode: u32,
    arg: impl Fn(usize) -> RootId,
    mut offset: usize,
    fields: &mut Vec<(&'static str, RootId)>,
) -> Result<EncodingOptions, RootedError> {
    if mode == WEBCRYPTO_MODE {
        for name in ["algorithm", "publicUsages", "privateUsages", "extractable"] {
            fields.push((name, arg(offset)));
            offset += 1
        }
        return Ok(EncodingOptions {
            public: None,
            private: None,
            cipher: None,
            passphrase: None,
        });
    }
    Ok(EncodingOptions {
        public: enc(c, arg(offset), arg(offset + PUBLIC_KIND))?,
        private: enc(c, arg(offset + PRIVATE_FORMAT), arg(offset + PRIVATE_KIND))?,
        cipher: c.string_text(arg(offset + CIPHER))?,
        passphrase: c
            .bytes_prefix_rooted(arg(offset + PASSPHRASE), usize::MAX)
            .map(Material::new),
    })
}

fn rsa_pss(
    c: &mut Context<'_>,
    arg: impl Fn(usize) -> RootId,
) -> Result<PssParameters, RootedError> {
    Ok(PssParameters {
        digest: digest(c, arg(PSS_DIGEST), false)?,
        mgf1: digest(c, arg(PSS_MGF1), true)?,
        salt: if is_nullish(c, arg(PSS_SALT)) {
            None
        } else {
            Some(number(c, arg(PSS_SALT))?)
        },
    })
}

fn rsa_parameters(
    c: &mut Context<'_>,
    mode: u32,
    arg: impl Fn(usize) -> RootId,
) -> Result<(Parameters, usize), RootedError> {
    let variant = number(c, arg(1))?;
    let bits = number(c, arg(RSA_BITS))?;
    let exponent = number(c, arg(RSA_EXPONENT))?;
    let (pss, offset) = if variant == RSA_PSS_VARIANT {
        (Some(rsa_pss(c, &arg)?), RSA_PSS_FIELDS)
    } else {
        (None, RSA_FIELDS)
    };
    let parameters = Parameters::Rsa {
        bits,
        exponent,
        // Web Crypto's RSA-PSS hash belongs to the CryptoKey
        // algorithm metadata. The generated RSA key itself must stay
        // unrestricted so exported key material can be imported with
        // a different hash, as Node permits. Native crypto key-pair
        // generation still honors the rsa-pss restrictions.
        pss: if mode == WEBCRYPTO_MODE { None } else { pss },
    };
    Ok((parameters, offset))
}

fn ec_parameters(
    c: &mut Context<'_>,
    arg: impl Fn(usize) -> RootId,
) -> Result<(Parameters, usize), RootedError> {
    let curve = string(c, arg(1))?;
    if !super::crypto_asymmetric_generate::curve_available(&curve) {
        return Err(throw_plain_coded(
            c,
            ErrorClass::TypeError,
            crate::modules::codes::CRYPTO_INVALID_CURVE,
            "Invalid EC curve name",
        ));
    }
    let explicit = !is_nullish(c, arg(EC_EXPLICIT)) && number(c, arg(EC_EXPLICIT))? == 0;
    Ok((Parameters::Ec { curve, explicit }, EC_FIELDS))
}

fn dsa_parameters(
    c: &mut Context<'_>,
    arg: impl Fn(usize) -> RootId,
) -> Result<(Parameters, usize), RootedError> {
    let divisor = c.to_number(arg(DSA_DIVISOR))?;
    let parameters = Parameters::Dsa {
        bits: number(c, arg(1))?,
        divisor_bits: (divisor >= 0.0).then_some(divisor as u32),
    };
    Ok((parameters, DSA_FIELDS))
}

fn dh_parameters(
    c: &mut Context<'_>,
    arg: impl Fn(usize) -> RootId,
) -> Result<(Parameters, usize), RootedError> {
    let (params, offset) = if let Some(group) = c.string_text(arg(1))? {
        if super::crypto_asymmetric_generate::standard_group(&group).is_err() {
            return Err(throw_plain_coded(
                c,
                ErrorClass::Error,
                crate::modules::codes::CRYPTO_UNKNOWN_DH_GROUP,
                "Unknown DH group",
            ));
        }
        (DhOwned::Group(group), DH_GROUP_FIELDS)
    } else {
        let params = match c.bytes_prefix_rooted(arg(1), usize::MAX) {
            Some(bytes) => DhOwned::Prime(bytes),
            None => DhOwned::Bits(number(c, arg(1))?),
        };
        (params, DH_PRIME_FIELDS)
    };
    let generator = if offset == DH_GROUP_FIELDS {
        STANDARD_GROUP_GENERATOR
    } else {
        number(c, arg(DH_GENERATOR))?
    };
    Ok((Parameters::Dh { params, generator }, offset))
}

fn named_parameters(
    c: &mut Context<'_>,
    mode: u32,
    arg: impl Fn(usize) -> RootId,
) -> Result<(Parameters, usize), RootedError> {
    let name = string(c, arg(1))?;
    let native =
        super::crypto_provider_facts::named_generation_algorithm(&name, mode == WEBCRYPTO_MODE)
            .ok_or_else(|| {
                throw_plain_coded(
                    c,
                    ErrorClass::TypeError,
                    crate::modules::codes::INVALID_ARG_VALUE,
                    &format!(
                        "The argument 'type' must be a supported key type. Received '{}'",
                        super::crypto_strings::null_terminated_prefix(&name)
                    ),
                )
            })?;
    Ok((Parameters::Named(native.into()), NAMED_FIELDS))
}

/// The family's parameters and the index of the first encoding argument after them.
fn family_parameters(
    c: &mut Context<'_>,
    family: Family,
    mode: u32,
    arg: impl Fn(usize) -> RootId,
) -> Result<(Parameters, usize), RootedError> {
    match family {
        Family::Rsa => rsa_parameters(c, mode, arg),
        Family::Ec => ec_parameters(c, arg),
        Family::Dsa => dsa_parameters(c, arg),
        Family::Dh => dh_parameters(c, arg),
        Family::Named => named_parameters(c, mode, arg),
    }
}

pub(crate) fn configure(
    c: &mut Context<'_>,
    family: Family,
    args: &[RootId],
) -> Result<(Request, Vec<(&'static str, RootId)>), RootedError> {
    let missing = c.undefined();
    let arg = |n: usize| args.get(n).copied().unwrap_or(missing);
    let mode = number(c, arg(0))?;
    let (parameters, offset) = family_parameters(c, family, mode, arg)?;
    let mut fields = vec![("mode", arg(0))];
    let encoding = encoding_options(c, mode, arg, offset, &mut fields)?;
    Ok((
        Request {
            parameters,
            encoding,
        },
        fields,
    ))
}
