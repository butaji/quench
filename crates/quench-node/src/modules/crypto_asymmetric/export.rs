use super::ffi::{EVP_PKEY_get_int_param, EVP_PKEY_get_utf8_string_param};
use super::pqc::pqc_seed_pkcs8;
use super::{Details, Encoding, Format, KeyError, OwnedKey};
use openssl::{
    pkey::{PKey, Private, Public},
    symm::Cipher,
};
use std::ffi::{CStr, CString};

/// The bytes a text parameter (a curve or group name) is read into.
const TEXT_PARAM_CAPACITY: usize = 128;

fn cipher(name: &str) -> Result<Cipher, KeyError> {
    let name = CString::new(name.split('\0').next().unwrap()).unwrap();
    let ptr = unsafe { openssl_sys::EVP_get_cipherbyname(name.as_ptr()) };
    if ptr.is_null() {
        Err(KeyError::Unsupported("unknown cipher"))
    } else {
        Ok(unsafe { Cipher::from_ptr(ptr) })
    }
}

fn export_public(
    k: &PKey<Public>,
    format: Format,
    encoding: Encoding,
    encrypted: bool,
) -> Result<Vec<u8>, KeyError> {
    if encrypted {
        return Err(KeyError::Unsupported("public key encryption"));
    }
    Ok(match (encoding, format) {
        (Encoding::Pkcs1, Format::Pem) => k.rsa()?.public_key_to_pem_pkcs1()?,
        (Encoding::Pkcs1, Format::Der) => k.rsa()?.public_key_to_der_pkcs1()?,
        (Encoding::Spki, Format::Pem) => k.public_key_to_pem()?,
        (Encoding::Spki, Format::Der) => k.public_key_to_der()?,
        _ => return Err(KeyError::Unsupported("public key encoding")),
    })
}

fn export_pkcs8_plain(k: &PKey<Private>, format: Format) -> Result<Vec<u8>, KeyError> {
    if let Some(encoded) = pqc_seed_pkcs8(k, format)? {
        return Ok(encoded);
    }
    Ok(match format {
        Format::Pem => k.private_key_to_pem_pkcs8()?,
        Format::Der => k.private_key_to_pkcs8()?,
    })
}

fn export_unencrypted_private(
    k: &PKey<Private>,
    format: Format,
    encoding: Encoding,
) -> Result<Vec<u8>, KeyError> {
    Ok(match (encoding, format) {
        (Encoding::Pkcs8, _) => return export_pkcs8_plain(k, format),
        (Encoding::Pkcs1, Format::Pem) => k.rsa()?.private_key_to_pem()?,
        (Encoding::Pkcs1, Format::Der) => k.rsa()?.private_key_to_der()?,
        (Encoding::Sec1, Format::Pem) => k.ec_key()?.private_key_to_pem()?,
        (Encoding::Sec1, Format::Der) => k.ec_key()?.private_key_to_der()?,
        _ => return Err(KeyError::Unsupported("private key encoding or encryption")),
    })
}

fn export_private(
    k: &PKey<Private>,
    format: Format,
    encoding: Encoding,
    cipher: Option<Cipher>,
    passphrase: Option<&[u8]>,
) -> Result<Vec<u8>, KeyError> {
    let Some(c) = cipher else {
        return export_unencrypted_private(k, format, encoding);
    };
    let passphrase = passphrase.unwrap();
    match (encoding, format) {
        (Encoding::Pkcs8, Format::Pem) => Ok(k.private_key_to_pem_pkcs8_passphrase(c, passphrase)?),
        (Encoding::Pkcs8, Format::Der) => Ok(k.private_key_to_pkcs8_passphrase(c, passphrase)?),
        (Encoding::Pkcs1, Format::Pem) => {
            Ok(k.rsa()?.private_key_to_pem_passphrase(c, passphrase)?)
        }
        (Encoding::Sec1, Format::Pem) => {
            Ok(k.ec_key()?.private_key_to_pem_passphrase(c, passphrase)?)
        }
        _ => Err(KeyError::Unsupported("private key encoding or encryption")),
    }
}

impl OwnedKey {
    pub fn export(
        &self,
        format: Format,
        encoding: Encoding,
        cipher_name: Option<&str>,
        passphrase: Option<&[u8]>,
    ) -> Result<Vec<u8>, KeyError> {
        if encoding == Encoding::Pkcs1 && self.key_type() != Some("rsa") {
            return Err(KeyError::Unsupported("PKCS1 requires an RSA key"));
        }
        if encoding == Encoding::Sec1 && self.key_type() != Some("ec") {
            return Err(KeyError::Unsupported("SEC1 requires an EC key"));
        }
        let cipher = cipher_name.map(cipher).transpose()?;
        if cipher.is_some() && passphrase.is_none() {
            return Err(KeyError::MissingPassphrase);
        }
        match self {
            Self::Public(k) => export_public(k, format, encoding, cipher.is_some()),
            Self::Private(k) => export_private(k, format, encoding, cipher, passphrase),
        }
    }
    pub fn details(&self) -> Result<Details, KeyError> {
        let mut d = Details::default();
        match self.key_type() {
            Some("rsa" | "rsa-pss") => self.rsa_details(&mut d)?,
            Some("ec") => {
                d.named_curve = self
                    .public_ref()
                    .ec_key()?
                    .group()
                    .curve_name()
                    .and_then(|n| n.short_name().ok())
                    .map(str::to_owned)
            }
            Some("dsa") => {
                let k = self.public_ref().dsa()?;
                d.modulus_length = Some(k.p().num_bits() as u32);
                d.divisor_length = Some(k.q().num_bits() as u32)
            }
            _ => {}
        }
        Ok(d)
    }
    fn rsa_details(&self, d: &mut Details) -> Result<(), KeyError> {
        let rsa = self.public_ref().rsa()?;
        d.modulus_length = Some(rsa.n().num_bits() as u32);
        d.public_exponent = Some(rsa.e().to_vec());
        if self.key_type() == Some("rsa-pss") {
            self.pss_details(d);
        }
        Ok(())
    }
    fn pss_details(&self, d: &mut Details) {
        let mut n = 0;
        if unsafe { EVP_PKEY_get_int_param(self.raw(), c"saltlen".as_ptr(), &mut n) } != 1 {
            return;
        }
        // OpenSSL uses a negative salt length for an unrestricted RSA-PSS key.
        // Node omits all PSS restrictions in that case.
        if n < 0 {
            return;
        }
        // OpenSSL can leave RFC 3447's empty/default RSASSA-PSS-params sequence
        // implicit. Node reports those defaults on constrained PSS keys.
        d.hash_algorithm = Some(
            self.text_param(c"digest")
                .unwrap_or_else(|| "sha1".to_owned()),
        );
        d.mgf1_hash_algorithm = Some(
            self.text_param(c"mgf1-digest")
                .unwrap_or_else(|| "sha1".to_owned()),
        );
        d.salt_length = Some(n)
    }
    fn text_param(&self, name: &CStr) -> Option<String> {
        let mut n = 0;
        let mut out = [0i8; TEXT_PARAM_CAPACITY];
        if unsafe {
            EVP_PKEY_get_utf8_string_param(
                self.raw(),
                name.as_ptr(),
                out.as_mut_ptr(),
                out.len(),
                &mut n,
            )
        } == 1
        {
            Some(
                unsafe { CStr::from_ptr(out.as_ptr()) }
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .replace("sha2-", "sha"),
            )
        } else {
            None
        }
    }
}
