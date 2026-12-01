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
use crate::modules::node_errors_shared_vm::{Plain, throw_plain_coded};
use quench_runtime::{RootId, RootedError};
use std::sync::Arc;
fn number(c: &mut Context<'_>, value: RootId) -> Result<u32, RootedError> {
    Ok(c.to_number(value)? as u32)
}
fn string(c: &mut Context<'_>, value: RootId) -> Result<String, RootedError> {
    c.string_text(value)?.ok_or_else(|| {
        throw_plain_coded(
            c,
            Plain::TypeError,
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
                Plain::TypeError,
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
        Some(NativeFormat::RawPublic) => {
            let compressed = match number(c, kind)? {
                2 => true,  // POINT_CONVERSION_COMPRESSED
                4 => false, // POINT_CONVERSION_UNCOMPRESSED
                _ => {
                    return Err(throw_plain_coded(
                        c,
                        Plain::TypeError,
                        crate::modules::codes::INVALID_ARG_VALUE,
                        "Unsupported raw public point conversion",
                    ));
                }
            };
            return Ok(Some(OutputEncoding::RawPublic { compressed }));
        }
        Some(NativeFormat::RawPrivate) => return Ok(Some(OutputEncoding::RawPrivate)),
        Some(NativeFormat::RawSeed) => return Ok(Some(OutputEncoding::RawSeed)),
        _ => {
            return Err(throw_plain_coded(
                c,
                Plain::TypeError,
                crate::modules::codes::INVALID_ARG_VALUE,
                "Unsupported native output format",
            ));
        }
    };
    let kind = NativeEncoding::from_native(number(c, kind)?)
        .ok_or_else(|| {
            throw_plain_coded(
                c,
                Plain::TypeError,
                crate::modules::codes::INVALID_ARG_VALUE,
                "Unsupported native output encoding",
            )
        })?
        .provider();
    Ok(Some(OutputEncoding::Bytes(format, kind)))
}
pub(crate) fn configure(
    c: &mut Context<'_>,
    family: Family,
    args: &[RootId],
) -> Result<(Request, Vec<(&'static str, RootId)>), RootedError> {
    let missing = c.undefined();
    let arg = |n: usize| args.get(n).copied().unwrap_or(missing);
    let mode = number(c, arg(0))?;
    let mut offset;
    let parameters = match family {
        Family::Rsa => {
            let variant = number(c, arg(1))?;
            let bits = number(c, arg(2))?;
            let exponent = number(c, arg(3))?;
            let pss = if variant == 1 {
                offset = 7;
                Some(PssParameters {
                    digest: digest(c, arg(4), false)?,
                    mgf1: digest(c, arg(5), true)?,
                    salt: if is_nullish(c, arg(6)) {
                        None
                    } else {
                        Some(number(c, arg(6))?)
                    },
                })
            } else {
                offset = 4;
                None
            };
            Parameters::Rsa {
                bits,
                exponent,
                // Web Crypto's RSA-PSS hash belongs to the CryptoKey
                // algorithm metadata. The generated RSA key itself must stay
                // unrestricted so exported key material can be imported with
                // a different hash, as Node permits. Native crypto key-pair
                // generation still honors the rsa-pss restrictions.
                pss: if mode == 2 { None } else { pss },
            }
        }
        Family::Ec => {
            offset = 3;
            let curve = string(c, arg(1))?;
            if !super::crypto_asymmetric_generate::curve_available(&curve) {
                return Err(throw_plain_coded(
                    c,
                    Plain::TypeError,
                    crate::modules::codes::CRYPTO_INVALID_CURVE,
                    "Invalid EC curve name",
                ));
            }
            Parameters::Ec {
                curve,
                explicit: !is_nullish(c, arg(2)) && number(c, arg(2))? == 0,
            }
        }
        Family::Dsa => {
            offset = 3;
            let divisor = c.to_number(arg(2))?;
            Parameters::Dsa {
                bits: number(c, arg(1))?,
                divisor_bits: (divisor >= 0.0).then_some(divisor as u32),
            }
        }
        Family::Dh => {
            let params = if let Some(group) = c.string_text(arg(1))? {
                offset = 2;
                if super::crypto_asymmetric_generate::standard_group(&group).is_err() {
                    return Err(throw_plain_coded(
                        c,
                        Plain::Error,
                        crate::modules::codes::CRYPTO_UNKNOWN_DH_GROUP,
                        "Unknown DH group",
                    ));
                }
                DhOwned::Group(group)
            } else {
                offset = 3;
                match c.bytes_prefix_rooted(arg(1), usize::MAX) {
                    Some(bytes) => DhOwned::Prime(bytes),
                    None => DhOwned::Bits(number(c, arg(1))?),
                }
            };
            let generator = if offset == 2 { 2 } else { number(c, arg(2))? };
            Parameters::Dh { params, generator }
        }
        Family::Named => {
            offset = 2;
            let name = string(c, arg(1))?;
            let native = super::crypto_provider_facts::named_generation_algorithm(&name, mode == 2)
                .ok_or_else(|| {
                    throw_plain_coded(
                        c,
                        Plain::TypeError,
                        crate::modules::codes::INVALID_ARG_VALUE,
                        &format!(
                            "The argument 'type' must be a supported key type. Received '{}'",
                            super::crypto_strings::null_terminated_prefix(&name)
                        ),
                    )
                })?;
            Parameters::Named(native.into())
        }
    };
    let mut fields = vec![("mode", arg(0))];
    let encoding = if mode == 2 {
        for name in ["algorithm", "publicUsages", "privateUsages", "extractable"] {
            fields.push((name, arg(offset)));
            offset += 1
        }
        EncodingOptions {
            public: None,
            private: None,
            cipher: None,
            passphrase: None,
        }
    } else {
        EncodingOptions {
            public: enc(c, arg(offset), arg(offset + 1))?,
            private: enc(c, arg(offset + 2), arg(offset + 3))?,
            cipher: c.string_text(arg(offset + 4))?,
            passphrase: c
                .bytes_prefix_rooted(arg(offset + 5), usize::MAX)
                .map(Material::new),
        }
    };
    Ok((
        Request {
            parameters,
            encoding,
        },
        fields,
    ))
}
