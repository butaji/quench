//! OpenSSL provider-backed Argon2 KDF used by Node's Argon2Job.
use super::crypto_kdf::Context;
use super::crypto_secret_material::Material;
use openssl::error::ErrorStack;
use openssl_sys::{OSSL_PARAM, OSSL_PARAM_construct_uint};
use std::ffi::CStr;

/// Node exposes Argon2Job only when the linked provider has all three modes.
pub(crate) fn available() -> bool {
    [c"ARGON2D", c"ARGON2I", c"ARGON2ID"]
        .into_iter()
        .all(|name| Context::fetch(name).is_ok())
}

pub(crate) fn derive(
    algorithm: u32,
    message: &[u8],
    nonce: &[u8],
    parallelism: u32,
    tag_length: usize,
    memory: u32,
    passes: u32,
    secret: &[u8],
    associated_data: &[u8],
) -> Result<Material, ErrorStack> {
    let name = algorithm_name(algorithm)?;
    if tag_length == 0 {
        return Err(ErrorStack::get());
    }
    let context = Context::fetch(name)?;
    // Node computes serially by default; lanes remain an Argon2 input, while
    // provider worker threads are an optional optimization.
    let mut costs = Costs {
        iterations: passes,
        lanes: parallelism,
        threads: if parallelism == 0 { 0 } else { 1 },
        memory,
    };
    let mut output = Material::new(vec![0; tag_length]);
    let params = argon2_params(message, nonce, secret, associated_data, &mut costs);
    if unsafe {
        openssl_sys::EVP_KDF_derive(
            context.as_ptr(),
            output.as_mut_ptr(),
            tag_length,
            params.as_ptr(),
        )
    } != 1
    {
        return Err(ErrorStack::get());
    }
    Ok(output)
}

/// The Argon2 variant a Node algorithm number names.
/// Argon2's type numbers: the variant the provider's `type` parameter names.
const ARGON2ID_TYPE: u32 = 2;

fn algorithm_name(algorithm: u32) -> Result<&'static CStr, ErrorStack> {
    match algorithm {
        0 => Ok(c"ARGON2D"),
        1 => Ok(c"ARGON2I"),
        ARGON2ID_TYPE => Ok(c"ARGON2ID"),
        _ => Err(ErrorStack::get()),
    }
}

/// The cost settings, which the provider reads through the pointers in the parameters.
struct Costs {
    iterations: u32,
    lanes: u32,
    threads: u32,
    memory: u32,
}

fn argon2_params(
    message: &[u8],
    nonce: &[u8],
    secret: &[u8],
    associated_data: &[u8],
    costs: &mut Costs,
) -> [OSSL_PARAM; 9] {
    unsafe {
        [
            octet_param(c"pass", message),
            octet_param(c"salt", nonce),
            octet_param(c"secret", secret),
            octet_param(c"ad", associated_data),
            OSSL_PARAM_construct_uint(c"iter".as_ptr(), &mut costs.iterations),
            OSSL_PARAM_construct_uint(c"lanes".as_ptr(), &mut costs.lanes),
            OSSL_PARAM_construct_uint(c"threads".as_ptr(), &mut costs.threads),
            OSSL_PARAM_construct_uint(c"memcost".as_ptr(), &mut costs.memory),
            openssl_sys::OSSL_PARAM_construct_end(),
        ]
    }
}

fn octet_param(name: &CStr, bytes: &[u8]) -> OSSL_PARAM {
    unsafe {
        openssl_sys::OSSL_PARAM_construct_octet_string(
            name.as_ptr(),
            bytes.as_ptr().cast_mut().cast(),
            bytes.len(),
        )
    }
}
