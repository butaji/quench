use super::KeyError;
use super::ffi::{PEM_read_bio_PrivateKey, PasswordCallback, d2i_PKCS8PrivateKey_bio};
use super::pqc::{DER_LONG_FORM_FLAG, DER_SEQUENCE, DER_SHORT_FORM_LIMIT};
use foreign_types::ForeignType;
use openssl::{
    error::ErrorStack,
    pkey::{PKey, Private},
};
use std::ffi::{c_char, c_int, c_void};

struct Password<'a> {
    bytes: Option<&'a [u8]>,
    requested: bool,
}

unsafe extern "C" fn password(out: *mut c_char, size: c_int, _: c_int, data: *mut c_void) -> c_int {
    let pass = unsafe { &mut *data.cast::<Password<'_>>() };
    pass.requested = true;
    let Some(bytes) = pass.bytes else { return -1 };
    if size < 0 || bytes.len() > size as usize {
        return -1;
    }
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), out.cast(), bytes.len()) };
    bytes.len() as c_int
}

/// A DER header in short form: a tag and one length byte.
const DER_SHORT_HEADER_BYTES: usize = 2;

fn encrypted_pkcs8(data: &[u8]) -> bool {
    if data.first() != Some(&DER_SEQUENCE) {
        return false;
    }
    let Some(&length) = data.get(1) else {
        return false;
    };
    let offset = if usize::from(length) < DER_SHORT_FORM_LIMIT {
        DER_SHORT_HEADER_BYTES
    } else {
        let n = (length & !DER_LONG_FORM_FLAG) as usize;
        if n == 0 || n > std::mem::size_of::<usize>() || data.len() < DER_SHORT_HEADER_BYTES + n {
            return false;
        }
        DER_SHORT_HEADER_BYTES + n
    };
    data.get(offset) == Some(&DER_SEQUENCE)
}

fn read_private_key(
    bio: *mut openssl_sys::BIO,
    state: &mut Password<'_>,
    pem: bool,
) -> *mut openssl_sys::EVP_PKEY {
    let data = (state as *mut Password<'_>).cast();
    let callback: PasswordCallback = Some(password);
    unsafe {
        if pem {
            PEM_read_bio_PrivateKey(bio, std::ptr::null_mut(), callback, data)
        } else {
            d2i_PKCS8PrivateKey_bio(bio, std::ptr::null_mut(), callback, data)
        }
    }
}

/// `openssl::version::number()` of OpenSSL 3.0.0.
const OPENSSL_3_NUMBER: std::ffi::c_long = 0x3000_0000;

fn decode_failure(data: &[u8], pass: Option<&[u8]>, pem: bool, requested: bool) -> KeyError {
    let errors = ErrorStack::get();
    if pass.is_none() && !pem && encrypted_pkcs8(data) {
        // Encrypted DER PKCS#8 is identifiable before invoking OpenSSL.
        // Node reports a missing-passphrase error for this encoding on
        // OpenSSL 3 as well, while encrypted PEM retains OpenSSL's native
        // decoder error when no passphrase was supplied.
        KeyError::MissingPassphrase
    } else if requested && pass.is_none() && openssl::version::number() < OPENSSL_3_NUMBER {
        KeyError::MissingPassphrase
    } else {
        KeyError::OpenSsl(errors)
    }
}

fn private_reader(data: &[u8], pass: Option<&[u8]>, pem: bool) -> Result<PKey<Private>, KeyError> {
    let length =
        c_int::try_from(data.len()).map_err(|_| KeyError::Unsupported("key input is too large"))?;
    let bio = unsafe { openssl_sys::BIO_new_mem_buf(data.as_ptr().cast(), length) };
    if bio.is_null() {
        return Err(KeyError::OpenSsl(ErrorStack::get()));
    }
    let mut state = Password {
        bytes: pass,
        requested: false,
    };
    let key = read_private_key(bio, &mut state, pem);
    unsafe { openssl_sys::BIO_free_all(bio) };
    if key.is_null() {
        Err(decode_failure(data, pass, pem, state.requested))
    } else {
        Ok(unsafe { PKey::from_ptr(key) })
    }
}

pub(super) fn private_pem(data: &[u8], pass: Option<&[u8]>) -> Result<PKey<Private>, KeyError> {
    private_reader(data, pass, true)
}

pub(super) fn private_pkcs8(data: &[u8], pass: Option<&[u8]>) -> Result<PKey<Private>, KeyError> {
    if encrypted_pkcs8(data) {
        private_reader(data, pass, false)
    } else {
        Ok(PKey::private_key_from_pkcs8(data)?)
    }
}
