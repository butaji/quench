use std::ffi::{c_char, c_int, c_void};

pub(super) type PasswordCallback =
    Option<unsafe extern "C" fn(*mut c_char, c_int, c_int, *mut c_void) -> c_int>;

unsafe extern "C" {
    pub(super) fn RSA_set0_multi_prime_params(
        rsa: *mut openssl_sys::RSA,
        primes: *mut *mut openssl_sys::BIGNUM,
        exps: *mut *mut openssl_sys::BIGNUM,
        coeffs: *mut *mut openssl_sys::BIGNUM,
        pnum: c_int,
    ) -> c_int;
    pub(super) fn RSA_get_multi_prime_extra_count(rsa: *const openssl_sys::RSA) -> c_int;
    pub(super) fn RSA_get0_multi_prime_factors(
        rsa: *const openssl_sys::RSA,
        primes: *mut *const openssl_sys::BIGNUM,
    ) -> c_int;
    pub(super) fn RSA_get0_multi_prime_crt_params(
        rsa: *const openssl_sys::RSA,
        exps: *mut *const openssl_sys::BIGNUM,
        coeffs: *mut *const openssl_sys::BIGNUM,
    ) -> c_int;
    pub(super) fn EVP_PKEY_private_check(ctx: *mut openssl_sys::EVP_PKEY_CTX) -> c_int;
    pub(super) fn OBJ_txt2nid(name: *const c_char) -> c_int;
    pub(super) fn EVP_PKEY_eq(
        a: *const openssl_sys::EVP_PKEY,
        b: *const openssl_sys::EVP_PKEY,
    ) -> c_int;
    pub(super) fn EVP_PKEY_get_utf8_string_param(
        key: *const openssl_sys::EVP_PKEY,
        name: *const c_char,
        out: *mut c_char,
        max: usize,
        len: *mut usize,
    ) -> c_int;
    pub(super) fn EVP_PKEY_get_int_param(
        key: *const openssl_sys::EVP_PKEY,
        name: *const c_char,
        out: *mut c_int,
    ) -> c_int;
    pub(super) fn PEM_read_bio_PrivateKey(
        bio: *mut openssl_sys::BIO,
        key: *mut *mut openssl_sys::EVP_PKEY,
        callback: PasswordCallback,
        data: *mut c_void,
    ) -> *mut openssl_sys::EVP_PKEY;
    pub(super) fn d2i_PKCS8PrivateKey_bio(
        bio: *mut openssl_sys::BIO,
        key: *mut *mut openssl_sys::EVP_PKEY,
        callback: PasswordCallback,
        data: *mut c_void,
    ) -> *mut openssl_sys::EVP_PKEY;
}
