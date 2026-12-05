//! `generateKey`: fresh HMAC and AES secret keys, and the asymmetric key pairs.

use super::*;

pub(super) fn generate_key_body(c: &mut Context<'_>, call: Call, args: &[RootId]) -> Outcome {
    let algorithm = arg(c, args, 0);
    let extractable = call.boolean(c, args, Arg::Second)?;
    let usages = call.usages(c, args, Arg::Third)?;
    let normalized = normalize(c, algorithm, Operation::GenerateKey)?;
    match normalized.algorithm {
        Algorithm::Hmac => generate_hmac(c, &normalized, extractable, usages),
        kind if kind.is_aes() => generate_aes(c, &normalized, extractable, usages),
        _ => generate_pair(c, &normalized, extractable, usages),
    }
}

/// An HMAC key: its hash, and its length in bits (the hash's block size by default).
fn generate_hmac(
    c: &mut Context<'_>,
    normalized: &Normalized,
    extractable: bool,
    usages: Vec<Usage>,
) -> Outcome {
    let kind = normalized.algorithm;
    let hash = hash_member(c, normalized, "HmacKeyGenParams")?;
    let length = optional_number_member(c, normalized, "length")?
        .map(|length| length as u32)
        .unwrap_or_else(|| hash.block_bits());
    check_usages(c, kind, &usages, kind.usages().0)?;
    if length == 0 {
        return Err(operation_failed(c));
    }
    let mut algorithm = KeyAlgorithm::new(kind);
    algorithm.hash = Some(hash);
    algorithm.length = Some(length);
    let bytes = random_secret(c, length.div_ceil(BITS_PER_BYTE) as usize)?;
    crypto_key(
        c,
        Arc::new(Key::Secret(Material::new(bytes))),
        algorithm,
        extractable,
        usages,
    )
}

/// An AES key of the `length` bits the parameters name.
fn generate_aes(
    c: &mut Context<'_>,
    normalized: &Normalized,
    extractable: bool,
    usages: Vec<Usage>,
) -> Outcome {
    let kind = normalized.algorithm;
    let length = number_member(c, normalized, "AesKeyGenParams", "length")? as u32;
    if !AES_KEY_BITS.contains(&length) {
        return Err(invalid_aes_length(c));
    }
    check_usages(c, kind, &usages, kind.usages().0)?;
    let mut algorithm = KeyAlgorithm::new(kind);
    algorithm.length = Some(length);
    let bytes = random_secret(c, (length / BITS_PER_BYTE) as usize)?;
    crypto_key(
        c,
        Arc::new(Key::Secret(Material::new(bytes))),
        algorithm,
        extractable,
        usages,
    )
}

fn random_secret(c: &mut Context<'_>, length: usize) -> Result<Vec<u8>, RootedError> {
    let mut bytes = vec![0; length];
    random::fill(&mut bytes).map_err(|stack| errors::openssl(c, stack))?;
    Ok(bytes)
}

fn generate_pair(
    c: &mut Context<'_>,
    normalized: &Normalized,
    extractable: bool,
    usages: Vec<Usage>,
) -> Outcome {
    let kind = normalized.algorithm;
    let (public_usages, private_usages) = kind.usages();
    let mut allowed = public_usages.to_vec();
    allowed.extend_from_slice(private_usages);
    let mut algorithm = KeyAlgorithm::new(kind);
    let generation = generation_params(c, normalized, &mut algorithm)?;
    check_usages(c, kind, &usages, &allowed)?;
    let private_usage = filter_usages(&usages, private_usages);
    let key = OwnedKey::generate(generation).map_err(|error| keys::key_error(c, error))?;
    let public = key.to_public().map_err(|error| keys::key_error(c, error))?;
    let public = crypto_key(
        c,
        Arc::new(Key::Asymmetric(public)),
        algorithm.clone(),
        true,
        filter_usages(&usages, public_usages),
    )?;
    let private = crypto_key(
        c,
        Arc::new(Key::Asymmetric(key)),
        algorithm,
        extractable,
        private_usage,
    )?;
    let pair = c.null_object_rooted()?;
    put(c, pair, "publicKey", public)?;
    put(c, pair, "privateKey", private)?;
    Ok(pair)
}

/// The key generation an algorithm's parameters describe, recording the parameters the
/// key's algorithm reports on `algorithm`.
fn generation_params(
    c: &mut Context<'_>,
    normalized: &Normalized,
    algorithm: &mut KeyAlgorithm,
) -> Result<Generation<'static>, RootedError> {
    let kind = normalized.algorithm;
    if kind.is_rsa() {
        return rsa_generation(c, normalized, algorithm);
    }
    if kind.is_ec() {
        let curve = curve_member(c, normalized, "EcKeyGenParams")?;
        algorithm.curve = Some(curve);
        return Ok(Generation::Ec {
            curve: openssl_curve(curve),
            explicit: false,
        });
    }
    Ok(Generation::Named(kind.okp_key().1))
}

fn rsa_generation(
    c: &mut Context<'_>,
    normalized: &Normalized,
    algorithm: &mut KeyAlgorithm,
) -> Result<Generation<'static>, RootedError> {
    let modulus = number_member(c, normalized, "RsaHashedKeyGenParams", "modulusLength")? as u32;
    let exponent = bytes_member(c, normalized, "RsaHashedKeyGenParams", "publicExponent")?;
    let hash = hash_member(c, normalized, "RsaHashedKeyGenParams")?;
    algorithm.modulus_length = Some(modulus);
    algorithm.hash = Some(hash);
    let value = exponent.iter().fold(0u64, |value, byte| {
        (value << BITS_PER_BYTE) | u64::from(*byte)
    });
    algorithm.public_exponent = Some(exponent);
    let Ok(exponent) = u32::try_from(value) else {
        return Err(operation_failed(c));
    };
    Ok(Generation::Rsa {
        bits: modulus,
        exponent,
        pss: None,
    })
}
