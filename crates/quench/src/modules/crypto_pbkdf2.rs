//! Provider PBKDF2 matching the configured SDK's ncrypto operation.
use super::crypto_digest::Digest;
use super::crypto_kdf::{int_param, utf8_param};
use super::crypto_secret_material::Material;
use openssl::error::ErrorStack;
use std::ffi::c_int;

pub(crate) fn derive(
    digest: &Digest,
    password: &[u8],
    salt: &[u8],
    iterations: u32,
    length: usize,
) -> Result<Material, ErrorStack> {
    check_bounds(password, salt, iterations, length)?;
    let name = digest.provider_name()?;
    // OpenSSL 3 SDK behavior permits short passwords/salts and iteration counts.
    let mut pkcs5: c_int = 1;
    let mut count = iterations as c_int;
    let params = unsafe {
        [
            openssl_sys::OSSL_PARAM_construct_octet_string(
                c"pass".as_ptr(),
                password.as_ptr().cast_mut().cast(),
                password.len(),
            ),
            int_param(c"pkcs5", &mut pkcs5),
            openssl_sys::OSSL_PARAM_construct_octet_string(
                c"salt".as_ptr(),
                salt.as_ptr().cast_mut().cast(),
                salt.len(),
            ),
            int_param(c"iter", &mut count),
            utf8_param(c"digest", name.cast_mut(), 0),
            openssl_sys::OSSL_PARAM_construct_end(),
        ]
    };
    let mut output = Material::new(vec![0; length]);
    crate::modules::crypto_kdf::derive(c"PBKDF2", &mut output, &params)?;
    Ok(output)
}

/// The sizes OpenSSL's C parameters can carry, and a non-empty output.
fn check_bounds(
    password: &[u8],
    salt: &[u8],
    iterations: u32,
    length: usize,
) -> Result<(), ErrorStack> {
    if password.len() > c_int::MAX as usize
        || salt.len() > c_int::MAX as usize
        || length > c_int::MAX as usize
        || iterations > c_int::MAX as u32
        || length == 0
    {
        return Err(ErrorStack::get());
    }
    Ok(())
}
