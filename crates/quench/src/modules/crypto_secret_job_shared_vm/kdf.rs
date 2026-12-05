//! Key derivation jobs: HKDF, PBKDF2 and Argon2 constructors and their input bounds.
use super::digests::named_digest;
use super::requests::{Argon2Request, HkdfRequest, Pbkdf2Request};
use super::*;

/// Argon2id, the largest Argon2 variant type a job may name.
pub(super) const ARGON2_ID: u32 = 2;

pub(crate) fn create_hkdf(
    c: &mut Context<'_>,
    job: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = c.undefined();
    let [
        mode_arg,
        digest_arg,
        key_arg,
        salt_arg,
        info_arg,
        length_arg,
    ]: [RootId; 6] = arguments(args, missing);
    let mode = uint(c, mode_arg)?;
    if mode > WEBCRYPTO {
        return Err(fail(c, "Invalid crypto job mode"));
    }
    let (request, is_key_handle) = hkdf_request(
        c,
        mode,
        [digest_arg, key_arg, salt_arg, info_arg, length_arg],
    )?;
    let fields = hkdf_fields(mode, is_key_handle, [mode_arg, key_arg, salt_arg, info_arg]);
    register(
        c,
        job,
        &fields,
        "DERIVEBITSREQUEST",
        Some(NativeRequest::Hkdf(request)),
    )
}
/// The record fields an HKDF job keeps: its synchronous arguments, which it reads back when run.
fn hkdf_fields(
    mode: u32,
    is_key_handle: bool,
    [mode_arg, key_arg, salt_arg, info_arg]: [RootId; 4],
) -> Vec<(&'static str, RootId)> {
    let mut fields = vec![("mode", mode_arg)];
    if mode == SYNC {
        if !is_key_handle {
            fields.push(("key", key_arg));
        }
        fields.push(("salt", salt_arg));
        fields.push(("info", info_arg));
    }
    fields
}
/// The validated HKDF request, and whether its key argument was a key handle.
/// The validated HKDF request, and whether its key argument was a key handle.
fn hkdf_request(
    c: &mut Context<'_>,
    mode: u32,
    args: [RootId; 5],
) -> Result<(HkdfRequest, bool), RootedError> {
    let [digest_arg, key_arg, salt_arg, info_arg, length_arg] = args;
    let name = c
        .string_text(digest_arg)?
        .ok_or_else(|| fail(c, "HKDF digest must be a string"))?;
    let digest = named_digest(c, &name)?;
    let (key, is_key_handle) = key_material(c, key_arg)?;
    let salt = c
        .bytes_prefix_rooted(salt_arg, usize::MAX)
        .ok_or_else(|| fail(c, "HKDF salt must be a BufferSource"))?;
    let info = c
        .bytes_prefix_rooted(info_arg, usize::MAX)
        .ok_or_else(|| fail(c, "HKDF info must be a BufferSource"))?;
    check_hkdf_sizes(
        c,
        [
            ("key", key.len()),
            ("salt", salt.len()),
            ("info", info.len()),
        ],
    )?;
    let length = hkdf_length(c, &digest, length_arg)?;
    let request = HkdfRequest {
        digest,
        key: (mode != SYNC || is_key_handle).then_some(key),
        salt: (mode != SYNC).then_some(salt),
        info: (mode != SYNC).then_some(info),
        length,
    };
    Ok((request, is_key_handle))
}
/// The derived length an HKDF job names, which may not exceed its digest's maximum.
fn hkdf_length(
    c: &mut Context<'_>,
    digest: &super::super::crypto_digest::Digest,
    arg: RootId,
) -> Result<usize, RootedError> {
    let length = uint(c, arg)? as usize;
    if length > super::super::crypto_hkdf::maximum(digest) {
        return Err(throw_plain_coded(
            c,
            Plain::RangeError,
            crate::modules::codes::CRYPTO_INVALID_KEYLEN,
            "Invalid key length",
        ));
    }
    Ok(length)
}
/// A key argument's bytes when it is a byte source, else the secret of a key handle.
/// The flag reports whether the argument was a handle.
fn key_material(
    c: &mut Context<'_>,
    arg: RootId,
) -> Result<(std::sync::Arc<Material>, bool), RootedError> {
    match c.bytes_prefix_rooted(arg, usize::MAX) {
        Some(bytes) => Ok((std::sync::Arc::new(Material::new(bytes)), false)),
        None => Ok((
            super::super::crypto_key_shared_vm::secret_bytes(c, arg)?,
            true,
        )),
    }
}
fn check_hkdf_sizes(c: &mut Context<'_>, sizes: [(&str, usize); 3]) -> Result<(), RootedError> {
    for (name, length) in sizes {
        if length > i32::MAX as usize {
            return Err(out_of_range(c, &format!("{name} is too big")));
        }
    }
    Ok(())
}
pub(crate) fn create_pbkdf2(
    c: &mut Context<'_>,
    job: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = c.undefined();
    let [
        mode_arg,
        password_arg,
        salt_arg,
        iterations_arg,
        length_arg,
        digest_arg,
    ]: [RootId; 6] = arguments(args, missing);
    let mode = uint(c, mode_arg)?;
    if mode > WEBCRYPTO {
        return Err(fail(c, "Invalid crypto job mode"));
    }
    let (request, handle) = pbkdf2_request(
        c,
        mode,
        [
            password_arg,
            salt_arg,
            iterations_arg,
            length_arg,
            digest_arg,
        ],
    )?;
    let fields = pbkdf2_fields(mode, handle, [mode_arg, password_arg, salt_arg]);
    register(
        c,
        job,
        &fields,
        "PBKDF2REQUEST",
        Some(NativeRequest::Pbkdf2(request)),
    )
}
/// The record fields a PBKDF2 job keeps: its synchronous arguments, which it reads back when run.
fn pbkdf2_fields(
    mode: u32,
    handle: bool,
    [mode_arg, password_arg, salt_arg]: [RootId; 3],
) -> Vec<(&'static str, RootId)> {
    let mut fields = vec![("mode", mode_arg)];
    if mode == SYNC {
        if !handle {
            fields.push(("password", password_arg));
        }
        fields.push(("salt", salt_arg));
    }
    fields
}
/// The validated PBKDF2 request, and whether its password argument was a key handle.
fn pbkdf2_request(
    c: &mut Context<'_>,
    mode: u32,
    args: [RootId; 5],
) -> Result<(Pbkdf2Request, bool), RootedError> {
    let [
        password_arg,
        salt_arg,
        iterations_arg,
        length_arg,
        digest_arg,
    ] = args;
    let (password, handle) = key_material(c, password_arg)?;
    let salt = c
        .bytes_prefix_rooted(salt_arg, usize::MAX)
        .ok_or_else(|| fail(c, "PBKDF2 salt must be a BufferSource"))?;
    check_pbkdf2_sizes(c, [("pass", password.len()), ("salt", salt.len())])?;
    let iterations = uint(c, iterations_arg)?;
    let length = uint(c, length_arg)?;
    check_pbkdf2_counts(c, [("iterations", iterations), ("length", length)])?;
    let name = c
        .string_text(digest_arg)?
        .ok_or_else(|| fail(c, "PBKDF2 digest must be a string"))?;
    let digest = named_digest(c, &name)?;
    let request = Pbkdf2Request {
        digest,
        password: (mode != SYNC || handle).then_some(password),
        salt: (mode != SYNC).then_some(salt),
        iterations,
        length: length as usize,
    };
    Ok((request, handle))
}
fn check_pbkdf2_sizes(c: &mut Context<'_>, sizes: [(&str, usize); 2]) -> Result<(), RootedError> {
    for (name, length) in sizes {
        if length > i32::MAX as usize {
            return Err(out_of_range(c, &format!("{name} is too large")));
        }
    }
    Ok(())
}
fn check_pbkdf2_counts(c: &mut Context<'_>, counts: [(&str, u32); 2]) -> Result<(), RootedError> {
    for (name, value) in counts {
        if value > i32::MAX as u32 {
            return Err(out_of_range(c, &format!("{name} must be <= {}", i32::MAX)));
        }
    }
    Ok(())
}
pub(crate) fn create_argon2(
    c: &mut Context<'_>,
    job: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let missing = c.undefined();
    let [mode_arg]: [RootId; 1] = arguments(args, missing);
    let request = argon2_request(c, args)?;
    register(
        c,
        job,
        &[("mode", mode_arg)],
        "ARGON2REQUEST",
        Some(NativeRequest::Argon2(request)),
    )
}
/// The validated Argon2 request: its message, salt, cost parameters, secret and associated data.
/// The validated Argon2 request: its message, salt, cost parameters, secret and associated data.
/// The validated Argon2 request: its message, salt, cost parameters, secret and associated data.
/// The fields are written in the order their arguments are read.
fn argon2_request(c: &mut Context<'_>, args: &[RootId]) -> Result<Argon2Request, RootedError> {
    let missing = c.undefined();
    let [
        mode_arg,
        message_arg,
        nonce_arg,
        parallelism_arg,
        tag_arg,
        memory_arg,
        passes_arg,
        secret_arg,
        data_arg,
        algorithm_arg,
    ]: [RootId; 10] = arguments(args, missing);
    let mode = uint(c, mode_arg)?;
    if mode > WEBCRYPTO {
        return Err(fail(c, "Invalid crypto job mode"));
    }
    Ok(Argon2Request {
        message: argon2_message(c, message_arg)?,
        nonce: argon2_bytes(c, nonce_arg, "Argon2 salt must be a BufferSource")?,
        parallelism: uint(c, parallelism_arg)?,
        tag_length: uint(c, tag_arg)? as usize,
        memory: uint(c, memory_arg)?,
        passes: uint(c, passes_arg)?,
        secret: argon2_bytes(c, secret_arg, "Argon2 secret must be a BufferSource")?,
        associated_data: argon2_bytes(
            c,
            data_arg,
            "Argon2 associated data must be a BufferSource",
        )?,
        algorithm: argon2_algorithm(c, algorithm_arg)?,
    })
}
/// The password of an Argon2 job: its bytes, or the secret of a key handle.
fn argon2_message(
    c: &mut Context<'_>,
    arg: RootId,
) -> Result<std::sync::Arc<Material>, RootedError> {
    match c.bytes_prefix_rooted(arg, i32::MAX as usize) {
        Some(bytes) => Ok(std::sync::Arc::new(Material::new(bytes))),
        None => super::super::crypto_key_shared_vm::secret_bytes(c, arg),
    }
}
/// The Argon2 variant type a job names, which may not exceed Argon2id.
fn argon2_algorithm(c: &mut Context<'_>, arg: RootId) -> Result<u32, RootedError> {
    let algorithm = uint(c, arg)?;
    if algorithm > ARGON2_ID {
        return Err(fail(c, "Invalid Argon2 algorithm type"));
    }
    Ok(algorithm)
}
/// An Argon2 byte input, bounded by an `int32` length, else the job's `what` failure.
fn argon2_bytes(c: &mut Context<'_>, arg: RootId, what: &str) -> Result<Vec<u8>, RootedError> {
    c.bytes_prefix_rooted(arg, i32::MAX as usize)
        .ok_or_else(|| fail(c, what))
}
