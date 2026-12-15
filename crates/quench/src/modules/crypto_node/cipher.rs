//! `Cipheriv` and `Decipheriv`, `getCiphers()` and `getCipherInfo()`.

use super::errors::{self, CryptoError};
use super::{Class, Native, attach, construct_if_called, with_variant};
use crate::modules::js::{Context, FOURTH_ARGUMENT, Outcome, THIRD_ARGUMENT, arg, put};
use crate::modules::string_decoder_codec::{self as decoder, DecoderState, Layout};
use foreign_types::ForeignTypeRef;
use openssl::cipher::{Cipher, CipherRef};
use quench_runtime::{RootId, RootedError};

#[path = "cipher/classes.rs"]
mod classes;
#[path = "cipher/info.rs"]
mod info;
#[path = "cipher/init.rs"]
mod init;
#[path = "cipher/operation.rs"]
mod operation;

pub(crate) use classes::build;
pub(crate) use info::{get_cipher_info, get_ciphers};
use init::{auth_tag_error, initialize, uint_option};
pub(crate) use operation::CipherState;
use operation::{TagState, UpdateError};

/// `EVP_CIPH_*_MODE` and the AEAD flag, from openssl/evp.h.
mod mode {
    pub(super) const STREAM: u64 = 0x0;
    pub(super) const ECB: u64 = 0x1;
    pub(super) const CBC: u64 = 0x2;
    pub(super) const CFB: u64 = 0x3;
    pub(super) const OFB: u64 = 0x4;
    pub(super) const CTR: u64 = 0x5;
    pub(super) const GCM: u64 = 0x6;
    pub(super) const CCM: u64 = 0x7;
    pub(super) const XTS: u64 = 0x10001;
    pub(super) const WRAP: u64 = 0x10002;
    pub(super) const OCB: u64 = 0x10003;
    pub(super) const MASK: u64 = 0xF0007;
    pub(super) const AEAD_FLAG: u64 = 0x20_0000;
}

/// The largest authentication tag, and GCM's valid tag lengths (NIST SP 800-38D).
const MAX_TAG_LENGTH: usize = 16;
const GCM_SHORT_TAG_LENGTHS: [usize; 2] = [4, 8];
const GCM_MIN_LONG_TAG_LENGTH: usize = 12;
/// ChaCha20-Poly1305's tag length and largest nonce.
const CHACHA20_POLY1305_TAG_LENGTH: usize = 16;
const CHACHA20_POLY1305_MAX_IV_LENGTH: usize = 12;
/// CCM's message bound for 12- and 13-byte nonces: 2^(8 * (15 - nonce length)) - 1.
const CCM_NONCE_MESSAGE_LIMITS: [(usize, usize); 2] = [(12, 0xFF_FFFF), (13, 0xFFFF)];

fn is_valid_gcm_tag_length(length: usize) -> bool {
    GCM_SHORT_TAG_LENGTHS.contains(&length)
        || (GCM_MIN_LONG_TAG_LENGTH..=MAX_TAG_LENGTH).contains(&length)
}

/// The cipher a name (or alias) fetches.
pub(crate) fn cipher_by_name(name: &str) -> Option<Cipher> {
    let _errors = crate::modules::crypto_provider_facts::ErrorScope::new();
    Cipher::fetch(None, name.split('\0').next().unwrap_or_default(), None).ok()
}

fn cipher_mode(cipher: &CipherRef) -> u64 {
    // SAFETY: the cipher is a live EVP_CIPHER.
    let flags = unsafe { openssl_sys::EVP_CIPHER_get_flags(cipher.as_ptr()) };
    flags & mode::MASK
}

fn is_aead(cipher: &CipherRef) -> bool {
    // SAFETY: the cipher is a live EVP_CIPHER.
    let flags = unsafe { openssl_sys::EVP_CIPHER_get_flags(cipher.as_ptr()) };
    matches!(cipher_mode(cipher), mode::GCM | mode::CCM | mode::OCB) || flags & mode::AEAD_FLAG != 0
}

fn is_chacha20_poly1305(cipher: &CipherRef) -> bool {
    cipher.nid() == openssl::nid::Nid::CHACHA20_POLY1305
}

/// The index of a canonical encoding name in the shared decoder's table.
fn encoding_index(name: &str) -> Option<usize> {
    super::canonical_encoding(name).and_then(|canonical| {
        decoder::ENCODINGS
            .iter()
            .position(|known| *known == canonical)
    })
}

/// `new Cipheriv(algorithm, key, iv[, options])`.
fn construct(c: &mut Context<'_>, this: RootId, args: &[RootId], decrypt: bool) -> Outcome {
    let class = if decrypt {
        Class::Decipheriv
    } else {
        Class::Cipheriv
    };
    if let Some(instance) = construct_if_called(c, this, class, args)? {
        return Ok(instance);
    }
    let (name, key, iv, options) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, THIRD_ARGUMENT),
        arg(c, args, FOURTH_ARGUMENT),
    );
    let name = super::string_argument(c, name, "cipher")?;
    let encoding = super::hash::string_option(c, options, "encoding")?;
    let key = super::keys::prepare_secret_key(c, key, encoding)?;
    let iv = if super::is_null(c, iv) {
        None
    } else {
        let undefined = c.undefined();
        Some(super::binary_like(c, iv, "iv", undefined)?)
    };
    let tag_length = uint_option(c, options, "authTagLength")?;
    let state = initialize(c, &name, &key, iv.as_deref(), tag_length, decrypt)?;
    attach(c, this, Native::Cipher(Box::new(state)))?;
    let null = c.null();
    put(c, this, "_decoder", null)?;
    put(c, this, "_options", options)?;
    Ok(c.undefined())
}

/// `new Cipheriv(algorithm, key, iv[, options])`.
pub(crate) fn cipheriv(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    construct(c, this, args, false)
}

/// `new Decipheriv(algorithm, key, iv[, options])`.
pub(crate) fn decipheriv(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    construct(c, this, args, true)
}

fn state<R>(
    c: &mut Context<'_>,
    this: RootId,
    f: impl FnOnce(&mut CipherState) -> R,
) -> Result<R, RootedError> {
    with_variant(c, this, |native| match native {
        Native::Cipher(state) => Some(f(state)),
        Native::Signer(..)
        | Native::Key(..)
        | Native::Ecdh(..)
        | Native::DiffieHellman(..)
        | Native::Certificate(..)
        | Native::CryptoKey(..) => None,
    })
}

/// The output of `update`/`final`: a Buffer, or text through the shared decoder.
fn output(
    c: &mut Context<'_>,
    this: RootId,
    bytes: Vec<u8>,
    encoding: RootId,
    last: bool,
) -> Outcome {
    let name = match c.string_text(encoding)? {
        Some(name) if c.truthy_rooted(encoding)? && name != "buffer" => name,
        _ => return super::buffer(c, bytes),
    };
    let Some(index) = encoding_index(&name) else {
        return Err(errors::throw(c, CryptoError::UnknownEncoding(name)));
    };
    let units = state(c, this, |state| {
        let decoder = state.decoder.get_or_insert_with(|| {
            let mut layout = [0u8; Layout::SIZE];
            layout[Layout::ENCODING] = index as u8;
            DecoderState(layout)
        });
        let mut units = decoder.decode(&bytes);
        if last {
            if let Ok(units) = units.as_mut() {
                units.extend(decoder.flush().unwrap_or_default());
            }
        }
        units
    })?;
    match units {
        Ok(units) => Ok(c.string_units_rooted(&units)),
        Err(_) => Err(errors::throw(
            c,
            CryptoError::Plain("Cannot create a string longer than the maximum string length"),
        )),
    }
}

fn update_bytes(c: &mut Context<'_>, this: RootId, bytes: &[u8]) -> Result<Vec<u8>, RootedError> {
    match state(c, this, |state| state.update(bytes))? {
        Ok(output) => Ok(output),
        Err(UpdateError::State) => Err(errors::throw(
            c,
            CryptoError::Plain("Trying to add data in unsupported state"),
        )),
        Err(UpdateError::MessageSize) => Err(errors::throw(c, CryptoError::InvalidMessageLength)),
        Err(UpdateError::OpenSsl(stack)) => Err(errors::openssl(c, stack)),
    }
}

/// `cipher.update(data[, inputEncoding][, outputEncoding])`.
pub(crate) fn update(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (data, input_encoding, output_encoding) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, THIRD_ARGUMENT),
    );
    let bytes = super::update_data(c, data, input_encoding)?;
    let result = update_bytes(c, this, &bytes)?;
    output(c, this, result, output_encoding, false)
}

fn final_bytes(c: &mut Context<'_>, this: RootId) -> Result<Vec<u8>, RootedError> {
    let (started, aead) = state(c, this, |state| (state.is_active(), state.aead))?;
    if !started {
        return Err(errors::throw(c, CryptoError::InvalidState(None)));
    }
    match state(c, this, CipherState::finish)? {
        Ok(output) => Ok(output),
        Err(stack) => {
            if !stack.errors().is_empty() {
                return Err(errors::openssl(c, stack));
            }
            let message = if aead {
                "Unsupported state or unable to authenticate data"
            } else {
                "Unsupported state"
            };
            Err(errors::throw(c, CryptoError::Plain(message)))
        }
    }
}

/// `cipher.final([outputEncoding])`.
pub(crate) fn final_(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let encoding = arg(c, args, 0);
    let bytes = final_bytes(c, this)?;
    output(c, this, bytes, encoding, true)
}

/// `cipher.setAutoPadding([autoPadding = true])`.
pub(crate) fn set_auto_padding(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let padding = arg(c, args, 0);
    let padding = super::is_undefined(c, padding) || c.truthy_rooted(padding)?;
    let applied = state(c, this, |state| match state.active_mut() {
        Some(context) => {
            context.set_padding(padding);
            true
        }
        None => false,
    })?;
    if !applied {
        return Err(errors::throw(
            c,
            CryptoError::InvalidState(Some("setAutoPadding")),
        ));
    }
    Ok(this)
}

/// `cipher.getAuthTag()`: after `final()` of an AEAD encryption.
pub(crate) fn get_auth_tag(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let tag = state(c, this, |state| {
        let finished = !state.is_active() && !state.decrypt;
        state
            .tag_length
            .filter(|length| finished && *length != 0)
            .map(|length| state.tag[..length].to_vec())
    })?;
    match tag {
        Some(tag) => super::buffer(c, tag),
        None => Err(errors::throw(
            c,
            CryptoError::InvalidState(Some("getAuthTag")),
        )),
    }
}

/// `decipher.setAuthTag(buffer[, encoding])`.
pub(crate) fn set_auth_tag(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (tag, encoding) = (arg(c, args, 0), arg(c, args, 1));
    let tag = super::binary_like(c, tag, "buffer", encoding)?;
    let ready = state(c, this, |state| {
        state.is_active() && state.aead && state.decrypt && state.tag_state == TagState::Unknown
    })?;
    if !ready {
        return Err(errors::throw(
            c,
            CryptoError::InvalidState(Some("setAuthTag")),
        ));
    }
    let valid = state(c, this, |state| {
        if state.mode == mode::GCM {
            state.tag_length.is_none_or(|length| length == tag.len())
                && is_valid_gcm_tag_length(tag.len())
        } else {
            state.tag_length == Some(tag.len())
        }
    })?;
    if !valid {
        return Err(auth_tag_error(
            c,
            format!("Invalid authentication tag length: {}", tag.len()),
        ));
    }
    state(c, this, |state| {
        state.tag_length = Some(tag.len());
        state.tag_state = TagState::Known;
        state.tag = [0; MAX_TAG_LENGTH];
        state.tag[..tag.len()].copy_from_slice(&tag);
    })?;
    Ok(this)
}

/// `cipher.setAAD(buffer[, options])`.
pub(crate) fn set_aad(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (aad, options) = (arg(c, args, 0), arg(c, args, 1));
    let encoding = super::hash::string_option(c, options, "encoding")?;
    let plaintext_length = uint_option(c, options, "plaintextLength")?;
    let aad = super::binary_like(c, aad, "aadbuf", encoding)?;
    let ccm = state(c, this, |state| state.mode == mode::CCM)?;
    if ccm && plaintext_length.is_none() {
        return Err(errors::throw(
            c,
            CryptoError::MissingArgs("options.plaintextLength required for CCM mode with AAD"),
        ));
    }
    let applied = state(c, this, |state| apply_aad(state, &aad, plaintext_length))?;
    if !applied {
        return Err(errors::throw(c, CryptoError::InvalidState(Some("setAAD"))));
    }
    Ok(this)
}

/// Feeds `aad` to an active AEAD cipher, first declaring the message length for CCM.
fn apply_aad(state: &mut CipherState, aad: &[u8], plaintext_length: Option<usize>) -> bool {
    if !state.is_active() || !state.aead {
        return false;
    }
    if state.mode == mode::CCM && !declare_ccm_length(state, plaintext_length.unwrap_or_default()) {
        return false;
    }
    state
        .active_mut()
        .is_some_and(|context| context.cipher_update(aad, None).is_ok())
}

/// Sets the CCM message length, which must fit the cipher's limit and precede AAD.
fn declare_ccm_length(state: &mut CipherState, length: usize) -> bool {
    if length > state.max_message_size || (state.decrypt && !state.pass_tag()) {
        return false;
    }
    state
        .active_mut()
        .is_some_and(|context| context.set_data_len(length).is_ok())
}

/// `_transform(chunk, encoding, callback)`: push the chunk's output.
pub(crate) fn transform(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (chunk, encoding, callback) = (
        arg(c, args, 0),
        arg(c, args, 1),
        arg(c, args, THIRD_ARGUMENT),
    );
    let bytes = super::update_data(c, chunk, encoding)?;
    let output = update_bytes(c, this, &bytes)?;
    let output = super::buffer(c, output)?;
    super::call_method(c, this, "push", &[output])?;
    let undefined = c.undefined();
    c.call_rooted(callback, undefined, &[])?;
    Ok(undefined)
}

/// `_flush(callback)`: push the final output, or fail the stream.
pub(crate) fn flush(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let callback = arg(c, args, 0);
    let undefined = c.undefined();
    match super::attempt(final_bytes(c, this))? {
        Ok(bytes) => {
            let bytes = super::buffer(c, bytes)?;
            super::call_method(c, this, "push", &[bytes])?;
            c.call_rooted(callback, undefined, &[])?;
        }
        Err(error) => {
            c.call_rooted(callback, undefined, &[error])?;
        }
    }
    Ok(undefined)
}

/// `crypto.createCipheriv(algorithm, key, iv[, options])`.
pub(crate) fn create_cipheriv(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let constructor = super::class(c, Class::Cipheriv)?;
    let values: Vec<RootId> = (0..=FOURTH_ARGUMENT).map(|index| arg(c, args, index)).collect();
    c.construct_rooted(constructor, constructor, &values)
}

/// `crypto.createDecipheriv(algorithm, key, iv[, options])`.
pub(crate) fn create_decipheriv(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let constructor = super::class(c, Class::Decipheriv)?;
    let values: Vec<RootId> = (0..=FOURTH_ARGUMENT).map(|index| arg(c, args, index)).collect();
    c.construct_rooted(constructor, constructor, &values)
}
