//! `crypto.getCiphers()` and `crypto.getCipherInfo()`: the provider's cipher names and a cipher's facts.
use super::init::uint_option;
use super::*;
use crate::modules::js::{Context, Outcome, arg, put};
use openssl::cipher::{Cipher, CipherRef};
use openssl::cipher_ctx::CipherCtx;
use quench_runtime::{RootId, RootedError};

/// `crypto.getCiphers()`: every cipher name the provider fetches, lowercase and sorted.
pub(crate) fn get_ciphers(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let names = super::super::registered_names(super::super::Registry::Ciphers, |name| {
        cipher_by_name(name).is_some()
    });
    super::super::string_array(c, &names)
}

/// The name `getCipherInfo` reports for each cipher mode.
const MODE_NAMES: [(u64, &str); 11] = [
    (mode::ECB, "ecb"),
    (mode::CBC, "cbc"),
    (mode::CFB, "cfb"),
    (mode::OFB, "ofb"),
    (mode::CTR, "ctr"),
    (mode::GCM, "gcm"),
    (mode::CCM, "ccm"),
    (mode::XTS, "xts"),
    (mode::WRAP, "wrap"),
    (mode::OCB, "ocb"),
    (mode::STREAM, "stream"),
];

fn mode_name(mode: u64) -> &'static str {
    MODE_NAMES
        .iter()
        .find(|(known, _)| *known == mode)
        .map_or("unknown", |(_, name)| *name)
}

/// `crypto.getCipherInfo(nameOrNid[, options])`.
pub(crate) fn get_cipher_info(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (name, options) = (arg(c, args, 0), arg(c, args, 1));
    let Some(cipher) = info_cipher(c, name)? else {
        return Ok(c.undefined());
    };
    if !super::super::is_undefined(c, options) {
        super::super::object_argument(c, options, "options")?;
    }
    let key_length = uint_option(c, options, "keyLength")?;
    let iv_length = uint_option(c, options, "ivLength")?;
    if let Some(length) = key_length {
        if !key_length_settable(c, &cipher, length)? {
            return Ok(c.undefined());
        }
    }
    if let Some(length) = iv_length {
        if !iv_length_valid(c, &cipher, length)? {
            return Ok(c.undefined());
        }
    }
    info_object(c, &cipher, key_length, iv_length)
}

/// The cipher a `getCipherInfo` name or NID fetches; any other argument type throws.
fn info_cipher(c: &mut Context<'_>, name: RootId) -> Result<Option<Cipher>, RootedError> {
    if let Some(text) = c.string_text(name)? {
        return Ok(cipher_by_name(&text));
    }
    let Some(nid) = c
        .rooted_value(name)
        .and_then(|value| value.as_number())
        .filter(|number| number.fract() == 0.0)
    else {
        return Err(errors::invalid_type(
            c,
            name,
            "nameOrNid",
            "of type string or number",
        ));
    };
    Ok(openssl::nid::Nid::from_raw(nid as i32)
        .short_name()
        .ok()
        .and_then(cipher_by_name))
}

/// Whether OpenSSL takes `length` as `cipher`'s key length.
fn key_length_settable(
    c: &mut Context<'_>,
    cipher: &CipherRef,
    length: usize,
) -> Result<bool, RootedError> {
    let mut context = CipherCtx::new().map_err(|stack| errors::openssl(c, stack))?;
    let settable = context.encrypt_init(Some(cipher), None, None).is_ok();
    Ok(settable && context.set_key_length(length).is_ok())
}

/// Whether `length` is a valid IV length: AEAD ciphers take any length OpenSSL accepts.
fn iv_length_valid(
    c: &mut Context<'_>,
    cipher: &CipherRef,
    length: usize,
) -> Result<bool, RootedError> {
    if !is_aead(cipher) {
        return Ok(length == cipher.iv_length());
    }
    let mut context = CipherCtx::new().map_err(|stack| errors::openssl(c, stack))?;
    let initialized = context.encrypt_init(Some(cipher), None, None).is_ok();
    Ok(initialized && context.set_iv_length(length).is_ok())
}

/// The `getCipherInfo` result: the cipher's mode, name, NID and the lengths it reports.
fn info_object(
    c: &mut Context<'_>,
    cipher: &CipherRef,
    key_length: Option<usize>,
    iv_length: Option<usize>,
) -> Outcome {
    let mode = cipher_mode(cipher);
    let result = c.object_rooted()?;
    let mode_text = c.string_rooted(mode_name(mode));
    put(c, result, "mode", mode_text)?;
    let short_name = cipher
        .nid()
        .short_name()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let name_text = c.string_rooted(&short_name);
    put(c, result, "name", name_text)?;
    let nid = c.number(f64::from(cipher.nid().as_raw()));
    put(c, result, "nid", nid)?;
    if mode != mode::STREAM {
        let block = c.number(cipher.block_size() as f64);
        put(c, result, "blockSize", block)?;
    }
    let iv = iv_length.unwrap_or_else(|| cipher.iv_length());
    if iv != 0 {
        let iv = c.number(iv as f64);
        put(c, result, "ivLength", iv)?;
    }
    let key = c.number(key_length.unwrap_or_else(|| cipher.key_length()) as f64);
    put(c, result, "keyLength", key)?;
    Ok(result)
}
