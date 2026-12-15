//! MAC jobs: HMAC and KMAC constructors, with their sign or verify operation.
use super::digests::named_digest;
use super::requests::HmacRequest;
use super::*;

pub(crate) fn create_hmac(
    c: &mut Context<'_>,
    job: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = c.undefined();
    let [mode_arg, operation_arg]: [RootId; 2] = arguments(args, missing);
    let mode = uint(c, mode_arg)?;
    if mode > WEBCRYPTO {
        return Err(fail(c, "Invalid crypto job mode"));
    }
    let verify = operation_is_verify(c, operation_arg, "Invalid HMAC operation")?;
    let request = hmac_job(c, verify, args)?;
    register(
        c,
        job,
        &[("mode", mode_arg)],
        "SIGNREQUEST",
        Some(PlainRequest::Hmac(request).into()),
    )
}
/// The validated HMAC request: its digest, key, data and, when verifying, its signature.
fn hmac_job(
    c: &mut Context<'_>,
    verify: bool,
    args: &[RootId],
) -> Result<HmacRequest, RootedError> {
    let missing = c.undefined();
    let [_, _, digest_arg, key_arg, data_arg, signature_arg]: [RootId; 6] =
        arguments(args, missing);
    let name = c
        .string_text(digest_arg)?
        .ok_or_else(|| fail(c, "HMAC digest must be a string"))?;
    let digest = named_digest(c, &name)?;
    let key = super::super::crypto_key_shared_vm::secret_bytes(c, key_arg)?;
    let data = c
        .bytes_prefix_rooted(data_arg, i32::MAX as usize)
        .ok_or_else(|| fail(c, "HMAC data must be a BufferSource"))?;
    let signature = optional_bytes(c, signature_arg, "HMAC signature must be a BufferSource")?;
    Ok(HmacRequest {
        digest,
        key,
        data,
        signature: if verify { signature } else { None },
    })
}

pub(crate) fn create_kmac(
    c: &mut Context<'_>,
    job: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = c.undefined();
    let [mode_arg, operation_arg]: [RootId; 2] = arguments(args, missing);
    let mode = uint(c, mode_arg)?;
    if mode > WEBCRYPTO {
        return Err(fail(c, "Invalid crypto job mode"));
    }
    let verify = operation_is_verify(c, operation_arg, "Invalid KMAC operation")?;
    let request = kmac_job(c, verify, args)?;
    register(
        c,
        job,
        &[("mode", mode_arg)],
        "SIGNREQUEST",
        Some(PlainRequest::Kmac(request).into()),
    )
}
/// The validated KMAC request: its key, variant, customization, output length and data.
/// The validated KMAC request: its key, variant, customization, output length and data.
fn kmac_job(
    c: &mut Context<'_>,
    verify: bool,
    args: &[RootId],
) -> Result<super::kmac_request::Request, RootedError> {
    let missing = c.undefined();
    let [
        _,
        _,
        key_arg,
        variant_arg,
        customization_arg,
        bits_arg,
        data_arg,
        signature_arg,
    ]: [RootId; 8] = arguments(args, missing);
    let key = super::super::crypto_key_shared_vm::secret_bytes(c, key_arg)?;
    let variant = kmac_variant(c, variant_arg)?;
    let customization = optional_bytes(
        c,
        customization_arg,
        "KMAC customization must be a BufferSource",
    )?
    .unwrap_or_default();
    let output_length = kmac_output_length(c, bits_arg)?;
    let data = c
        .bytes_prefix_rooted(data_arg, i32::MAX as usize)
        .ok_or_else(|| fail(c, "KMAC data must be a BufferSource"))?;
    let signature = optional_bytes(c, signature_arg, "KMAC signature must be a BufferSource")?;
    Ok(super::kmac_request::Request {
        key,
        variant,
        data,
        customization,
        output_length,
        signature: if verify { signature } else { None },
    })
}
/// The output length of a KMAC job in bytes; its bit length must be whole bytes.
fn kmac_output_length(c: &mut Context<'_>, arg: RootId) -> Result<usize, RootedError> {
    let bits = uint(c, arg)?;
    if bits % u8::BITS != 0 {
        return Err(fail(c, "Invalid KMAC output length"));
    }
    Ok((bits / u8::BITS) as usize)
}
/// Whether a MAC job verifies (true) or signs (false); any other operation fails with `text`.
fn operation_is_verify(c: &mut Context<'_>, arg: RootId, text: &str) -> Result<bool, RootedError> {
    let value = uint(c, arg)?;
    if value == super::super::crypto_signature_request::Mode::Sign as u32 {
        Ok(false)
    } else if value == super::super::crypto_signature_request::Mode::Verify as u32 {
        Ok(true)
    } else {
        Err(fail(c, text))
    }
}
fn kmac_variant(
    c: &mut Context<'_>,
    arg: RootId,
) -> Result<super::kmac_request::Variant, RootedError> {
    match c.string_text(arg)?.as_deref() {
        Some("KMAC128") => Ok(super::kmac_request::Variant::Kmac128),
        Some("KMAC256") => Ok(super::kmac_request::Variant::Kmac256),
        _ => Err(fail(c, "Invalid KMAC algorithm")),
    }
}
/// An optional byte input: `undefined` is absent, any other value must be a byte source.
fn optional_bytes(
    c: &mut Context<'_>,
    arg: RootId,
    what: &str,
) -> Result<Option<Vec<u8>>, RootedError> {
    if c.rooted_value(arg)
        .is_some_and(|value| value.is_undefined())
    {
        return Ok(None);
    }
    c.bytes_prefix_rooted(arg, i32::MAX as usize)
        .map(Some)
        .ok_or_else(|| fail(c, what))
}
