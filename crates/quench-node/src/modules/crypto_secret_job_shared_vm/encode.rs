//! Encodes a crypto job's native output into the JavaScript value its callback receives.
use super::errors::native_error;
use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};

pub(super) fn encode_output(
    c: &mut Context<'_>,
    record: RootId,
    output: Output,
    mode: u32,
) -> Result<RootId, RootedError> {
    match output {
        #[cfg(quench_openssl_provider)]
        Output::Random(bytes) => encode_random(c, record, bytes),
        #[cfg(quench_openssl_provider)]
        Output::Signature(output) => encode_signature(c, output),
        Output::Key(material) => encode(c, record, material, mode),
        #[cfg(quench_openssl_provider)]
        Output::Digest(bytes) | Output::Cipher(bytes) => encode_bytes(c, &bytes),
        #[cfg(quench_openssl_provider)]
        Output::Derived(material) => encode_bytes(c, &material),
        #[cfg(quench_openssl_provider)]
        Output::Buffer(material) => super::super::buffer_shared_vm::from_vec(c, material.to_vec()),
        #[cfg(quench_openssl_provider)]
        Output::KeyPair(pair) => encode_pair(c, record, pair, mode),
        #[cfg(quench_openssl_provider)]
        Output::Kem(result) => encode_kem(c, result, mode),
    }
}
fn encode(
    c: &mut Context<'_>,
    record: RootId,
    bytes: Material,
    mode: u32,
) -> Result<RootId, RootedError> {
    let algorithm = get(c, record, "algorithm")?;
    let usages = get(c, record, "usages")?;
    let extractable = get(c, record, "extractable")?;
    super::super::crypto_key_shared_vm::generated_secret(
        c,
        bytes,
        if mode == WEBCRYPTO {
            Some((algorithm, usages, extractable))
        } else {
            None
        },
    )
}
#[cfg(quench_openssl_provider)]
fn encode_random(
    c: &mut Context<'_>,
    record: RootId,
    bytes: Material,
) -> Result<RootId, RootedError> {
    let destination = get(c, record, "randomDestination")?;
    let setter = get(c, record, "randomSetter")?;
    super::super::crypto_provider_shared_vm::random_write(c, destination, setter, &bytes)?;
    Ok(c.undefined())
}
#[cfg(quench_openssl_provider)]
fn encode_signature(
    c: &mut Context<'_>,
    output: super::super::crypto_signature_request::Output,
) -> Result<RootId, RootedError> {
    match output {
        super::super::crypto_signature_request::Output::Signature(bytes) => encode_bytes(c, &bytes),
        super::super::crypto_signature_request::Output::Verified(value) => Ok(c.boolean(value)),
    }
}
#[cfg(quench_openssl_provider)]
pub(crate) fn encode_bytes(c: &mut Context<'_>, bytes: &[u8]) -> Result<RootId, RootedError> {
    c.with_startup_intrinsics(|c| {
        let global = c.global_root()?;
        let ctor = get(c, global, "Uint8Array")?;
        let proto = get(c, ctor, "prototype")?;
        let proto = c.prototype_rooted(proto)?;
        let key = c.string_rooted("buffer");
        let descriptor = c.own_property_descriptor_rooted(proto, key)?;
        let getter = get(c, descriptor, "get")?;
        let bytes = c.uint8_array_rooted(bytes)?;
        c.call_rooted(getter, bytes, &[])
    })
}
#[cfg(quench_openssl_provider)]
fn encode_kem(
    c: &mut Context<'_>,
    result: super::kem_request::Result,
    mode: u32,
) -> Result<RootId, RootedError> {
    if mode == WEBCRYPTO {
        return encode_webcrypto_kem(c, &result);
    }
    let shared_key = super::super::buffer_shared_vm::from_bytes(c, &result.shared_key)?;
    if result.decapsulation {
        return Ok(shared_key);
    }
    let ciphertext = super::super::buffer_shared_vm::from_bytes(c, &result.ciphertext)?;
    c.array_rooted(&[shared_key, ciphertext])
}
#[cfg(quench_openssl_provider)]
fn encode_webcrypto_kem(
    c: &mut Context<'_>,
    result: &super::kem_request::Result,
) -> Result<RootId, RootedError> {
    let shared_key = encode_bytes(c, &result.shared_key)?;
    if result.decapsulation {
        return Ok(shared_key);
    }
    let ciphertext = encode_bytes(c, &result.ciphertext)?;
    let output = c.object_rooted()?;
    install_members(
        c,
        output,
        &[
            Member::Data(Key::Name("sharedKey"), DataValue::Capture(0)),
            Member::Data(Key::Name("ciphertext"), DataValue::Capture(1)),
        ],
        Attrs::ENUMERABLE,
        &[shared_key, ciphertext],
    )?;
    Ok(output)
}
#[cfg(quench_openssl_provider)]
fn encode_pair(
    c: &mut Context<'_>,
    record: RootId,
    pair: super::super::crypto_keypair_request::Pair,
    mode: u32,
) -> Result<RootId, RootedError> {
    if mode == WEBCRYPTO {
        return encode_webcrypto_pair(c, record, pair);
    }
    let public = encode_pair_key(c, pair.public, pair.encoding.public, None, None)?;
    let private = encode_pair_key(
        c,
        pair.private,
        pair.encoding.private,
        pair.encoding.cipher.as_deref(),
        pair.encoding.passphrase.as_deref(),
    )?;
    c.array_rooted(&[public, private])
}
#[cfg(quench_openssl_provider)]
fn encode_webcrypto_pair(
    c: &mut Context<'_>,
    record: RootId,
    pair: super::super::crypto_keypair_request::Pair,
) -> Result<RootId, RootedError> {
    let algorithm = get(c, record, "algorithm")?;
    let pub_usage = get(c, record, "publicUsages")?;
    let priv_usage = get(c, record, "privateUsages")?;
    let extractable = get(c, record, "extractable")?;
    let yes = c.boolean(true);
    let public = super::super::crypto_key_shared_vm::generated_asymmetric(
        c,
        pair.public,
        Some((algorithm, pub_usage, yes)),
    )?;
    let private = super::super::crypto_key_shared_vm::generated_asymmetric(
        c,
        pair.private,
        Some((algorithm, priv_usage, extractable)),
    )?;
    let result = c.object_rooted()?;
    install_members(
        c,
        result,
        &[
            Member::Data(Key::Name("publicKey"), DataValue::Capture(0)),
            Member::Data(Key::Name("privateKey"), DataValue::Capture(1)),
        ],
        Attrs::ENUMERABLE,
        &[public, private],
    )?;
    Ok(result)
}
#[cfg(quench_openssl_provider)]
fn encode_pair_key(
    c: &mut Context<'_>,
    key: std::sync::Arc<super::super::crypto_asymmetric::OwnedKey>,
    encoding: Option<super::super::crypto_keypair_request::OutputEncoding>,
    cipher: Option<&str>,
    passphrase: Option<&[u8]>,
) -> Result<RootId, RootedError> {
    use super::super::crypto_keypair_request::OutputEncoding;
    let Some(encoding) = encoding else {
        return super::super::crypto_key_shared_vm::generated_asymmetric(c, key, None);
    };
    let (format, encoding) = match encoding {
        OutputEncoding::Bytes(format, encoding) => (format, encoding),
        OutputEncoding::Jwk => {
            let target = c.object_rooted()?;
            return super::super::crypto_asymmetric_shared_vm::export_owned_jwk(
                c, &key, target, false,
            );
        }
        raw @ (OutputEncoding::RawPublic { .. } | OutputEncoding::RawPrivate) => {
            return encode_raw(c, &key, raw);
        }
        OutputEncoding::RawSeed => {
            return Err(fail(c, "Native raw seed encoding is not yet implemented"));
        }
    };
    let bytes = Material::new(
        key.export(format, encoding, cipher, passphrase)
            .map_err(|e| native_error(c, Failure::KeyPair(e)))?,
    );
    if format == super::super::crypto_asymmetric::Format::Pem {
        let text = std::str::from_utf8(&bytes)
            .map_err(|_| RootedError::host("Native PEM is not UTF-8"))?;
        Ok(c.string_rooted(text))
    } else {
        super::super::buffer_shared_vm::from_bytes(c, &bytes)
    }
}
#[cfg(quench_openssl_provider)]
fn encode_raw(
    c: &mut Context<'_>,
    key: &super::super::crypto_asymmetric::OwnedKey,
    encoding: super::super::crypto_keypair_request::OutputEncoding,
) -> Result<RootId, RootedError> {
    use super::super::crypto_keypair_request::OutputEncoding;
    let raw = match encoding {
        OutputEncoding::RawPublic { compressed } => key.raw_public(compressed),
        OutputEncoding::Bytes(..)
        | OutputEncoding::Jwk
        | OutputEncoding::RawPrivate
        | OutputEncoding::RawSeed => key.raw_private(),
    };
    let bytes = Material::new(raw.map_err(|error| native_error(c, Failure::KeyPair(error)))?);
    super::super::buffer_shared_vm::from_bytes(c, &bytes)
}
