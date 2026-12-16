//! OpenSSL EVP_MAC request used by the Web Crypto KMAC job.
use crate::modules::crypto_secret_material::Material;
use crate::modules::node_errors_shared_vm::ensure;
use openssl::error::ErrorStack;
use openssl_sys::{EVP_MAC, EVP_MAC_CTX, OSSL_PARAM};
use std::{
    ffi::{c_char, c_void},
    ptr,
    sync::Arc,
};

#[derive(Clone, Copy)]
pub(crate) enum Variant {
    Kmac128,
    Kmac256,
}

pub(crate) struct Request {
    pub(crate) key: Arc<Material>,
    pub(crate) variant: Variant,
    pub(crate) data: Vec<u8>,
    pub(crate) customization: Vec<u8>,
    pub(crate) output_length: usize,
    pub(crate) signature: Option<Vec<u8>>,
}

struct MacContext {
    mac: *mut EVP_MAC,
    context: *mut EVP_MAC_CTX,
}

impl Drop for MacContext {
    fn drop(&mut self) {
        unsafe {
            if !self.context.is_null() {
                openssl_sys::EVP_MAC_CTX_free(self.context);
            }
            if !self.mac.is_null() {
                openssl_sys::EVP_MAC_free(self.mac);
            }
        }
    }
}

impl Request {
    pub(crate) fn run(
        self,
    ) -> Result<crate::modules::crypto_signature_request::Output, ErrorStack> {
        let owner = self.new_context()?;
        self.start(&owner)?;
        let output = self.finalize(&owner)?;
        if let Some(signature) = self.signature {
            let verified = output.len() == signature.len()
                && (output.is_empty() || openssl::memcmp::eq(&output, &signature));
            Ok(crate::modules::crypto_signature_request::Output::Verified(
                verified,
            ))
        } else {
            Ok(crate::modules::crypto_signature_request::Output::Signature(
                output,
            ))
        }
    }

    fn new_context(&self) -> Result<MacContext, ErrorStack> {
        let name = match self.variant {
            Variant::Kmac128 => c"KMAC128",
            Variant::Kmac256 => c"KMAC256",
        };
        let mac =
            unsafe { openssl_sys::EVP_MAC_fetch(ptr::null_mut(), name.as_ptr(), ptr::null()) };
        if mac.is_null() {
            return Err(ErrorStack::get());
        }
        let context = unsafe { openssl_sys::EVP_MAC_CTX_new(mac) };
        if context.is_null() {
            unsafe { openssl_sys::EVP_MAC_free(mac) };
            return Err(ErrorStack::get());
        }
        Ok(MacContext { mac, context })
    }

    fn start(&self, owner: &MacContext) -> Result<(), ErrorStack> {
        let mut output_length = self.output_length;
        let parameters = self.parameters(&mut output_length);
        let initialized = unsafe {
            openssl_sys::EVP_MAC_init(
                owner.context,
                self.key.as_ptr(),
                self.key.len(),
                parameters.as_ptr(),
            )
        } == 1;
        ensure(!initialized, || ErrorStack::get())?;
        if unsafe {
            openssl_sys::EVP_MAC_update(owner.context, self.data.as_ptr(), self.data.len())
        } != 1
        {
            return Err(ErrorStack::get());
        }
        Ok(())
    }

    // EVP_MAC's KMAC provider requires an explicit output size. The
    // customization parameter is omitted when empty, matching Node's
    // native KmacJob implementation.
    fn parameters(&self, output_length: &mut usize) -> Vec<OSSL_PARAM> {
        let mut parameters =
            vec![unsafe { OSSL_PARAM_construct_size_t(c"size".as_ptr(), output_length) }];
        if !self.customization.is_empty() {
            parameters.push(unsafe {
                openssl_sys::OSSL_PARAM_construct_octet_string(
                    c"custom".as_ptr(),
                    self.customization.as_ptr().cast_mut().cast::<c_void>(),
                    self.customization.len(),
                )
            });
        }
        parameters.push(unsafe { openssl_sys::OSSL_PARAM_construct_end() });
        parameters
    }

    fn finalize(&self, owner: &MacContext) -> Result<Vec<u8>, ErrorStack> {
        // Keep a valid output pointer for zero-length signatures while
        // advertising a zero output capacity to EVP_MAC, as Node does.
        let mut output = Vec::new();
        output
            .try_reserve_exact(self.output_length.max(1))
            .map_err(|_| ErrorStack::get())?;
        output.resize(self.output_length.max(1), 0);
        let mut written = 0;
        if unsafe {
            openssl_sys::EVP_MAC_final(
                owner.context,
                output.as_mut_ptr(),
                &mut written,
                self.output_length,
            )
        } != 1
            || written > self.output_length
        {
            return Err(ErrorStack::get());
        }
        output.truncate(written);
        Ok(output)
    }
}

unsafe extern "C" {
    fn OSSL_PARAM_construct_size_t(name: *const c_char, value: *mut usize) -> OSSL_PARAM;
}
