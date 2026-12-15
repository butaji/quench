//! Asymmetric jobs: RSA-OAEP cipher, Diffie-Hellman bits, and KEM encapsulation and decapsulation.
use super::digests::named_digest_plain;
use super::requests::{DhBitsRequest, RsaCipherRequest};
use super::*;

/// The key variant of RSA-OAEP, the only one an RSA cipher job accepts.
pub(super) const RSA_OAEP_VARIANT: u32 = 2;

pub(crate) fn create_rsa_cipher(
    c: &mut Context<'_>,
    job: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = c.undefined();
    let [mode_arg]: [RootId; 1] = arguments(args, missing);
    let request = rsa_cipher_request(c, args)?;
    register(
        c,
        job,
        &[("mode", mode_arg)],
        "RSA_CIPHERREQUEST",
        Some(PlainRequest::RsaCipher(request).into()),
    )
}
/// The validated RSA-OAEP cipher job: its direction, key, data, digest and label.
/// The validated RSA-OAEP cipher job: its direction, key, data, digest and label.
fn rsa_cipher_request(
    c: &mut Context<'_>,
    args: &[RootId],
) -> Result<RsaCipherRequest, RootedError> {
    let missing = c.undefined();
    let [
        mode_arg,
        cipher_arg,
        handle_arg,
        data_arg,
        variant_arg,
        digest_arg,
        label_arg,
    ]: [RootId; 7] = arguments(args, missing);
    let encrypt = cipher_direction(c, mode_arg, cipher_arg, "RSA")?;
    let key = rsa_key(c, handle_arg, encrypt)?;
    let data = c
        .bytes_prefix_rooted(data_arg, usize::MAX)
        .ok_or_else(|| fail(c, "RSA input must be a byte source"))?;
    if uint(c, variant_arg)? != RSA_OAEP_VARIANT {
        return Err(fail(c, "Unsupported RSA cipher key variant"));
    }
    let name = c
        .string_text(digest_arg)?
        .ok_or_else(|| fail(c, "RSA digest must be a string"))?;
    let digest = named_digest_plain(c, &name)?;
    let label = c
        .bytes_prefix_rooted(label_arg, usize::MAX)
        .unwrap_or_default();
    Ok(RsaCipherRequest {
        key,
        encrypt,
        data,
        digest,
        label,
    })
}
/// The RSA key a cipher job uses: its public key to encrypt, its private key to decrypt.
fn rsa_key(
    c: &mut Context<'_>,
    handle: RootId,
    encrypt: bool,
) -> Result<std::sync::Arc<super::super::crypto_asymmetric::OwnedKey>, RootedError> {
    let key = super::super::crypto_asymmetric_shared_vm::key(c, handle)?
        .ok_or_else(|| fail(c, "Invalid RSA CryptoKey handle"))?;
    let expected_kind = if encrypt {
        super::super::crypto_asymmetric::KeyKind::Public
    } else {
        super::super::crypto_asymmetric::KeyKind::Private
    };
    if key.kind() != expected_kind {
        return Err(fail(c, "Invalid RSA CryptoKey type"));
    }
    Ok(key)
}

pub(crate) fn create_dh_bits(
    c: &mut Context<'_>,
    job: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = c.undefined();
    let [mode_arg]: [RootId; 1] = arguments(args, missing);
    let mode = uint(c, mode_arg)?;
    if mode != WEBCRYPTO {
        return Err(fail(c, "Invalid Diffie-Hellman crypto job mode"));
    }
    let (private_key, public_key) = dh_keys(c, args)?;
    let request = DhBitsRequest {
        private_key,
        public_key,
    };
    register(
        c,
        job,
        &[("mode", mode_arg)],
        "DHBITSREQUEST",
        Some(PlainRequest::DhBits(request).into()),
    )
}
/// The private and public keys of a Diffie-Hellman bits job, imported from its key arguments.
fn dh_keys(
    c: &mut Context<'_>,
    args: &[RootId],
) -> Result<
    (
        std::sync::Arc<super::super::crypto_asymmetric::OwnedKey>,
        std::sync::Arc<super::super::crypto_asymmetric::OwnedKey>,
    ),
    RootedError,
> {
    let missing = c.undefined();
    let [_, p1, p2, p3, p4, p5, q1, q2, q3, q4, q5]: [RootId; 11] = arguments(args, missing);
    let public_kind = c.number(NODE_KEY_TYPE_PUBLIC);
    let private_kind = c.number(NODE_KEY_TYPE_PRIVATE);
    let public_args = [public_kind, p1, p2, p3, p4, p5];
    let private_args = [private_kind, q1, q2, q3, q4, q5];
    let public_key = super::super::crypto_asymmetric_shared_vm::import_input(
        c,
        super::super::crypto_asymmetric::KeyKind::Public,
        &public_args,
    )?;
    let private_key = super::super::crypto_asymmetric_shared_vm::import_input(
        c,
        super::super::crypto_asymmetric::KeyKind::Private,
        &private_args,
    )?;
    if !matches!(
        (public_key.key_type(), private_key.key_type()),
        (Some(public), Some(private)) if public == private
    ) {
        return Err(fail(c, "Incompatible key types for Diffie-Hellman"));
    }
    Ok((private_key, public_key))
}

pub(crate) fn create_kem_encapsulate(
    c: &mut Context<'_>,
    job: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = c.undefined();
    let [mode_arg]: [RootId; 1] = arguments(args, missing);
    check_kem_mode(c, mode_arg)?;
    let key = super::super::crypto_asymmetric_shared_vm::import_input(
        c,
        super::super::crypto_asymmetric::KeyKind::Public,
        args,
    )?;
    let request = super::kem_request::Request::encapsulate(key);
    register(
        c,
        job,
        &[("mode", mode_arg)],
        "KEM_ENCAPSULATEJOB",
        Some(PlainRequest::Kem(request).into()),
    )
}

pub(crate) fn create_kem_decapsulate(
    c: &mut Context<'_>,
    job: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = c.undefined();
    let [mode_arg, _, _, _, _, _, ciphertext_arg]: [RootId; 7] = arguments(args, missing);
    check_kem_mode(c, mode_arg)?;
    let key = super::super::crypto_asymmetric_shared_vm::import_input(
        c,
        super::super::crypto_asymmetric::KeyKind::Private,
        args,
    )?;
    let ciphertext = c
        .bytes_prefix_rooted(ciphertext_arg, i32::MAX as usize)
        .ok_or_else(|| fail(c, "KEM ciphertext must be a BufferSource"))?;
    let request = super::kem_request::Request::decapsulate(key, ciphertext);
    register(
        c,
        job,
        &[("mode", mode_arg)],
        "KEM_DECAPSULATEJOB",
        Some(PlainRequest::Kem(request).into()),
    )
}
/// A KEM job runs in the async, sync or WebCrypto mode.
fn check_kem_mode(c: &mut Context<'_>, arg: RootId) -> Result<(), RootedError> {
    let mode = uint(c, arg)?;
    if mode == ASYNC || mode == SYNC || mode == WEBCRYPTO {
        Ok(())
    } else {
        Err(fail(c, "Invalid KEM crypto job mode"))
    }
}
