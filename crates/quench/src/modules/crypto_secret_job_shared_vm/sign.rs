//! Signature jobs: the constructor for asymmetric sign and verify, with IEEE P1363 conversion.
use super::digests::named_digest_plain;
use super::errors::native_error;
use super::*;
use openssl::pkey::Id;

/// The IEEE P1363 encoding value that a signature job's encoding argument names.
const P1363_ENCODING: i32 = super::super::crypto_signature_request::Encoding::P1363 as i32;

pub(crate) fn create_sign(
    c: &mut Context<'_>,
    job: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = c.undefined();
    let [
        mode_arg,
        operation_arg,
        key_a,
        key_b,
        key_c,
        key_d,
        key_e,
        data_arg,
        digest_arg,
        salt_arg,
        padding_arg,
        encoding_arg,
        context_arg,
        signature_arg,
    ]: [RootId; 14] = arguments(args, missing);
    let mode = uint(c, mode_arg)?;
    let verify =
        uint(c, operation_arg)? == super::super::crypto_signature_request::Mode::Verify as u32;
    let keys = [key_a, key_b, key_c, key_d, key_e];
    let rest = [
        data_arg,
        digest_arg,
        salt_arg,
        padding_arg,
        encoding_arg,
        context_arg,
        signature_arg,
    ];
    let request = sign_request(c, mode, verify, keys, rest)?;
    let fields = sign_fields(mode, [mode_arg, data_arg, signature_arg, context_arg]);
    let native = Some(RecordedRequest::Sign(request).into());
    register(c, job, &fields, "SIGNREQUEST", native)
}
/// The request a sign job holds: its key, digest, data, options, context and signature.
fn sign_request(
    c: &mut Context<'_>,
    mode: u32,
    verify: bool,
    keys: [RootId; 5],
    [
        data_arg,
        digest_arg,
        salt_arg,
        padding_arg,
        encoding_arg,
        context_arg,
        signature_arg,
    ]: [RootId; 7],
) -> Result<super::super::crypto_signature_request::Request, RootedError> {
    let key = sign_key(c, verify, keys)?;
    let (data, digest) = sign_input(c, mode, data_arg, digest_arg)?;
    let mut options = sign_options(c, salt_arg, padding_arg, encoding_arg)?;
    let context = sign_context(c, mode, context_arg)?;
    let signature = sign_signature(c, mode, &key, verify, &mut options, signature_arg)?;
    Ok(super::super::crypto_signature_request::Request {
        key,
        digest,
        data,
        signature,
        verify,
        options,
        context,
    })
}
/// The data to sign and the digest it is signed with, when the job names one.
/// The data a sign job holds when it is not synchronous, and the digest it names.
fn sign_input(
    c: &mut Context<'_>,
    mode: u32,
    data_arg: RootId,
    digest_arg: RootId,
) -> Result<
    (
        Option<Vec<u8>>,
        Option<std::sync::Arc<super::super::crypto_digest::Digest>>,
    ),
    RootedError,
> {
    let data = c
        .bytes_prefix_rooted(data_arg, usize::MAX)
        .ok_or_else(|| fail(c, "Signature data must be a BufferSource"))?;
    let digest = c
        .string_text(digest_arg)?
        .map(|name| named_digest_plain(c, &name))
        .transpose()?;
    Ok(((mode != SYNC).then_some(data), digest))
}
/// The signature a verify job reads, converted from IEEE P1363 when its key requires it,
/// with whether it was converted.
/// The signature a sign job holds: a verify job's signature, converted from IEEE P1363 when its
/// key requires it, kept when the job is not synchronous or was converted.
fn sign_signature(
    c: &mut Context<'_>,
    mode: u32,
    key: &super::super::crypto_asymmetric::OwnedKey,
    verify: bool,
    options: &mut super::super::crypto_asymmetric_operations::SignatureOptions,
    arg: RootId,
) -> Result<Option<Vec<u8>>, RootedError> {
    let mut signature = read_signature(c, verify, arg)?;
    let converted = convert_p1363(c, key, verify, options, &mut signature)?;
    Ok(if mode != SYNC || converted {
        signature
    } else {
        None
    })
}
/// The key a sign job imports: its public key to verify, its private key to sign.
fn sign_key(
    c: &mut Context<'_>,
    verify: bool,
    keys: [RootId; 5],
) -> Result<std::sync::Arc<super::super::crypto_asymmetric::OwnedKey>, RootedError> {
    let kind = if verify {
        super::super::crypto_asymmetric::KeyKind::Public
    } else {
        super::super::crypto_asymmetric::KeyKind::Private
    };
    let target = c.number(if verify {
        NODE_KEY_TYPE_PUBLIC
    } else {
        NODE_KEY_TYPE_PRIVATE
    });
    let [key_a, key_b, key_c, key_d, key_e] = keys;
    let input = [target, key_a, key_b, key_c, key_d, key_e];
    super::super::crypto_asymmetric_shared_vm::import_input(c, kind, &input)
}
fn sign_options(
    c: &mut Context<'_>,
    salt_arg: RootId,
    padding_arg: RootId,
    encoding_arg: RootId,
) -> Result<super::super::crypto_asymmetric_operations::SignatureOptions, RootedError> {
    let salt_length = optional_i32(c, salt_arg)?;
    let padding = optional_i32(c, padding_arg)?.map(openssl::rsa::Padding::from_raw);
    let ieee_p1363 = optional_i32(c, encoding_arg)? == Some(P1363_ENCODING);
    Ok(
        super::super::crypto_asymmetric_operations::SignatureOptions {
            padding,
            salt_length,
            ieee_p1363,
        },
    )
}
/// A numeric option: `undefined` is absent, any other value converts to an `int32`.
fn optional_i32(c: &mut Context<'_>, arg: RootId) -> Result<Option<i32>, RootedError> {
    if c.rooted_value(arg)
        .is_some_and(|value| value.is_undefined())
    {
        Ok(None)
    } else {
        Ok(Some(c.to_number(arg)? as i32))
    }
}
/// The context string a sign job holds when it is not synchronous; it may be at most 255 bytes.
fn sign_context(
    c: &mut Context<'_>,
    mode: u32,
    arg: RootId,
) -> Result<Option<Vec<u8>>, RootedError> {
    let context = c.bytes_prefix_rooted(arg, usize::MAX);
    if context.as_ref().is_some_and(|bytes| {
        bytes.len() > super::super::crypto_signature_request::MAX_CONTEXT_STRING_BYTES
    }) {
        return Err(out_of_range(c, "context string must be at most 255 bytes"));
    }
    Ok(context.filter(|_| mode != SYNC))
}
fn read_signature(
    c: &mut Context<'_>,
    verify: bool,
    arg: RootId,
) -> Result<Option<Vec<u8>>, RootedError> {
    if !verify {
        return Ok(None);
    }
    c.bytes_prefix_rooted(arg, usize::MAX)
        .map(Some)
        .ok_or_else(|| fail(c, "Signature must be a BufferSource"))
}
/// An ECDSA or DSA signature the job reads as IEEE P1363 is converted to the DER form
/// OpenSSL verifies, and the job then reads it as DER. Returns whether it converted.
fn convert_p1363(
    c: &mut Context<'_>,
    key: &super::super::crypto_asymmetric::OwnedKey,
    verify: bool,
    options: &mut super::super::crypto_asymmetric_operations::SignatureOptions,
    signature: &mut Option<Vec<u8>>,
) -> Result<bool, RootedError> {
    let eligible =
        verify && options.ieee_p1363 && matches!(key.public_ref().id(), Id::EC | Id::DSA);
    let Some(raw) = signature.as_deref().filter(|_| eligible) else {
        return Ok(false);
    };
    let der = super::super::crypto_asymmetric_operations::from_p1363(key.public_ref(), raw)
        .map_err(|error| native_error(c, Failure::Sign(error)))?
        .unwrap_or_default();
    *signature = Some(der);
    options.ieee_p1363 = false;
    Ok(true)
}
/// The arguments a synchronous sign job reads back from the job's record.
fn sign_fields(
    mode: u32,
    [mode_arg, data_arg, signature_arg, context_arg]: [RootId; 4],
) -> Vec<(&'static str, RootId)> {
    let mut fields = vec![("mode", mode_arg)];
    if mode == SYNC {
        fields.extend([
            ("data", data_arg),
            ("signature", signature_arg),
            ("context", context_arg),
        ]);
    }
    fields
}
