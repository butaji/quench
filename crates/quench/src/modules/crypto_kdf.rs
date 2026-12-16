//! OpenSSL provider KDFs: the fetched algorithm's owning lifetime, the one derive call, and the
//! parameter constructors the KDFs share.
use openssl::error::ErrorStack;
use openssl_sys::{EVP_KDF, EVP_KDF_CTX, OSSL_PARAM};
use std::{
    ffi::{CStr, c_char, c_int},
    ptr::{self, NonNull},
};

unsafe extern "C" {
    fn OSSL_PARAM_construct_int(name: *const c_char, value: *mut c_int) -> OSSL_PARAM;
    fn OSSL_PARAM_construct_utf8_string(
        name: *const c_char,
        value: *mut c_char,
        len: usize,
    ) -> OSSL_PARAM;
}

/// An `int` parameter, read through `value` while the parameters are in use.
pub(crate) fn int_param(name: &CStr, value: *mut c_int) -> OSSL_PARAM {
    unsafe { OSSL_PARAM_construct_int(name.as_ptr(), value) }
}

/// A UTF-8 string parameter, read through `value` while the parameters are in use.
pub(crate) fn utf8_param(name: &CStr, value: *mut c_char, len: usize) -> OSSL_PARAM {
    unsafe { OSSL_PARAM_construct_utf8_string(name.as_ptr(), value, len) }
}

struct Algorithm(NonNull<EVP_KDF>);

impl Drop for Algorithm {
    fn drop(&mut self) {
        unsafe { openssl_sys::EVP_KDF_free(self.0.as_ptr()) }
    }
}

struct Context {
    pointer: NonNull<EVP_KDF_CTX>,
    _algorithm: Algorithm,
}

impl Context {
    fn fetch(name: &CStr) -> Result<Self, ErrorStack> {
        let algorithm = Algorithm(
            NonNull::new(unsafe {
                openssl_sys::EVP_KDF_fetch(ptr::null_mut(), name.as_ptr(), ptr::null())
            })
            .ok_or_else(ErrorStack::get)?,
        );
        let pointer = NonNull::new(unsafe { openssl_sys::EVP_KDF_CTX_new(algorithm.0.as_ptr()) })
            .ok_or_else(ErrorStack::get)?;
        Ok(Self {
            pointer,
            _algorithm: algorithm,
        })
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        unsafe { openssl_sys::EVP_KDF_CTX_free(self.pointer.as_ptr()) }
    }
}

/// Whether the linked provider fetches the KDF `name`.
pub(crate) fn available(name: &CStr) -> bool {
    Context::fetch(name).is_ok()
}

/// Derives `output.len()` bytes with the KDF `name` and its `params`.
pub(crate) fn derive(
    name: &CStr,
    output: &mut [u8],
    params: &[OSSL_PARAM],
) -> Result<(), ErrorStack> {
    let context = Context::fetch(name)?;
    if unsafe {
        openssl_sys::EVP_KDF_derive(
            context.pointer.as_ptr(),
            output.as_mut_ptr(),
            output.len(),
            params.as_ptr(),
        )
    } != 1
    {
        return Err(ErrorStack::get());
    }
    Ok(())
}
