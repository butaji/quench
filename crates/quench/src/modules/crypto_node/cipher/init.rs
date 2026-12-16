//! Node's `CipherBase::InitIv`: fetch the cipher, check the IV, key and AEAD tag, then key the context.
use super::operation::{CipherState, Lifecycle};
use super::*;
use crate::modules::node_errors_shared_vm::ensure;
use foreign_types::ForeignTypeRef;
use openssl::cipher::CipherRef;
use openssl::cipher_ctx::CipherCtx;

/// `options[name]`, which must be an unsigned 32-bit integer when present.
pub(super) fn uint_option(
    c: &mut Context<'_>,
    options: RootId,
    name: &str,
) -> Result<Option<usize>, RootedError> {
    let value = super::super::option(c, options, name)?;
    if super::super::is_undefined(c, value) {
        return Ok(None);
    }
    let valid = c
        .rooted_value(value)
        .and_then(|value| value.as_number())
        .filter(|number| number.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(number));
    match valid {
        Some(number) => Ok(Some(number as usize)),
        None => Err(errors::invalid_value(
            c,
            value,
            &format!("options.{name}"),
            "is invalid",
        )),
    }
}

pub(super) fn auth_tag_error(c: &mut Context<'_>, message: String) -> RootedError {
    errors::throw(c, CryptoError::InvalidAuthTag(message))
}

pub(super) fn initialize(
    c: &mut Context<'_>,
    name: &str,
    key: &[u8],
    iv: Option<&[u8]>,
    tag_length: Option<usize>,
    decrypt: bool,
) -> Result<CipherState, RootedError> {
    let Some(cipher) = cipher_by_name(name) else {
        return Err(errors::throw(c, CryptoError::UnknownCipher));
    };
    let iv = iv.unwrap_or_default();
    let aead = is_aead(&cipher);
    if invalid_iv(&cipher, aead, iv) {
        return Err(errors::throw(c, CryptoError::InvalidIv));
    }
    let mode = cipher_mode(&cipher);
    let mut context = open_context(c, &cipher, mode, decrypt)?;
    if key.len() != cipher.key_length() && context.set_key_length(key.len()).is_err() {
        return Err(errors::throw(c, CryptoError::InvalidKeyLength));
    }
    let mut state = CipherState::new(decrypt, mode, aead);
    if aead {
        aead_setup(c, &mut state, &mut context, &cipher, name, iv, tag_length)?;
    }
    ensure(!set_key_and_iv(&mut context, decrypt, key, iv), || {
        errors::throw(c, CryptoError::InvalidKeyLength)
    })?;
    state.lifecycle = Lifecycle::Active(context);
    Ok(state)
}

/// The IV rules: a cipher with an IV needs one, a non-AEAD IV has the cipher's length, and
/// ChaCha20-Poly1305's IV is bounded.
fn invalid_iv(cipher: &CipherRef, aead: bool, iv: &[u8]) -> bool {
    let expected = cipher.iv_length();
    let has_iv = !iv.is_empty();
    (!has_iv && expected != 0)
        || (!aead && has_iv && iv.len() != expected)
        || (is_chacha20_poly1305(cipher) && iv.len() > CHACHA20_POLY1305_MAX_IV_LENGTH)
}

/// A context for `cipher`'s direction, with OpenSSL's wrap-mode flag set for wrap ciphers.
fn open_context(
    c: &mut Context<'_>,
    cipher: &CipherRef,
    mode: u64,
    decrypt: bool,
) -> Result<CipherCtx, RootedError> {
    let openssl_error = |c: &mut Context<'_>, stack| errors::openssl(c, stack);
    let mut context = CipherCtx::new().map_err(|stack| openssl_error(c, stack))?;
    let initialized = if decrypt {
        context.decrypt_init(Some(cipher), None, None)
    } else {
        context.encrypt_init(Some(cipher), None, None)
    };
    initialized.map_err(|stack| openssl_error(c, stack))?;
    if mode == mode::WRAP {
        // SAFETY: the context is live; wrap modes must be allowed before use.
        unsafe {
            openssl_sys::EVP_CIPHER_CTX_set_flags(
                context.as_ptr(),
                openssl_sys::EVP_CIPHER_CTX_FLAG_WRAP_ALLOW,
            )
        };
    }
    Ok(context)
}

/// Keys the context and sets its IV; true when OpenSSL accepts both.
fn set_key_and_iv(context: &mut CipherCtx, decrypt: bool, key: &[u8], iv: &[u8]) -> bool {
    let keyed = if decrypt {
        context.decrypt_init(None, Some(key), Some(iv))
    } else {
        context.encrypt_init(None, Some(key), Some(iv))
    };
    keyed.is_ok()
}

/// The AEAD parameters: the IV length, then the tag length, and CCM's message bound by nonce.
fn aead_setup(
    c: &mut Context<'_>,
    state: &mut CipherState,
    context: &mut CipherCtx,
    cipher: &CipherRef,
    name: &str,
    iv: &[u8],
    tag_length: Option<usize>,
) -> Result<(), RootedError> {
    if context.set_iv_length(iv.len()).is_err() {
        return Err(errors::throw(c, CryptoError::InvalidIv));
    }
    if state.mode == mode::GCM {
        return gcm_tag_length(c, state, tag_length);
    }
    let length = aead_tag_length(c, cipher, name, tag_length)?;
    if context.set_tag_length(length).is_err() {
        let message = format!("Invalid authentication tag length: {length}");
        return Err(auth_tag_error(c, message));
    }
    state.tag_length = Some(length);
    if state.mode == mode::CCM {
        for (nonce, limit) in CCM_NONCE_MESSAGE_LIMITS {
            if iv.len() == nonce {
                state.max_message_size = limit;
            }
        }
    }
    Ok(())
}

/// GCM's tag length is optional, and must be one NIST allows when given.
fn gcm_tag_length(
    c: &mut Context<'_>,
    state: &mut CipherState,
    tag_length: Option<usize>,
) -> Result<(), RootedError> {
    if let Some(length) = tag_length {
        if !is_valid_gcm_tag_length(length) {
            let message = format!("Invalid authentication tag length: {length}");
            return Err(auth_tag_error(c, message));
        }
        state.tag_length = Some(length);
    }
    Ok(())
}

/// The tag length of a non-GCM AEAD: ChaCha20-Poly1305 has a default, the others require one.
fn aead_tag_length(
    c: &mut Context<'_>,
    cipher: &CipherRef,
    name: &str,
    tag_length: Option<usize>,
) -> Result<usize, RootedError> {
    match tag_length {
        Some(length) => Ok(length),
        None if is_chacha20_poly1305(cipher) => Ok(CHACHA20_POLY1305_TAG_LENGTH),
        None => Err(auth_tag_error(
            c,
            format!("authTagLength required for {name}"),
        )),
    }
}
