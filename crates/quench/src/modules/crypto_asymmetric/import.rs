use super::private_read::{private_pem, private_pkcs8};
use super::{Encoding, Format, KeyError, KeyKind, OwnedKey};
use openssl::{
    ec::EcKey,
    error::ErrorStack,
    pkey::{PKey, Private, Public},
    rsa::Rsa,
    x509::X509,
};

fn read_private(
    data: &[u8],
    format: Format,
    encoding: Option<Encoding>,
    passphrase: Option<&[u8]>,
) -> Result<PKey<Private>, KeyError> {
    Ok(match format {
        Format::Pem => private_pem(data, passphrase)?,
        Format::Der => match encoding.ok_or(KeyError::Unsupported("DER encoding is required"))? {
            Encoding::Pkcs1 => {
                let rsa = Rsa::private_key_from_der(data)
                    .map_err(|_| KeyError::UnsupportedPrivatePkcs1)?;
                PKey::from_rsa(rsa)?
            }
            Encoding::Pkcs8 => private_pkcs8(data, passphrase)?,
            Encoding::Sec1 => PKey::from_ec_key(EcKey::private_key_from_der(data)?)?,
            Encoding::Spki => {
                return Err(KeyError::Unsupported("SPKI does not contain a private key"));
            }
        },
    })
}

fn read_public(
    data: &[u8],
    format: Format,
    encoding: Option<Encoding>,
) -> Result<PKey<Public>, ErrorStack> {
    match format {
        Format::Pem => PKey::public_key_from_pem(data)
            .or_else(|_| Rsa::public_key_from_pem_pkcs1(data).and_then(PKey::from_rsa))
            .or_else(|_| X509::from_pem(data).and_then(|x| x.public_key())),
        Format::Der => match encoding {
            Some(Encoding::Pkcs1) => Rsa::public_key_from_der_pkcs1(data).and_then(PKey::from_rsa),
            Some(Encoding::Spki) => PKey::public_key_from_der(data),
            _ => Err(ErrorStack::get()),
        },
    }
}

impl OwnedKey {
    pub fn import(
        kind: KeyKind,
        data: &[u8],
        format: Format,
        encoding: Option<Encoding>,
        passphrase: Option<&[u8]>,
        named_curve: Option<&str>,
    ) -> Result<Self, KeyError> {
        if named_curve.is_some() {
            return Err(KeyError::Unsupported(
                "raw EC input requires separate named-curve import",
            ));
        }
        if kind == KeyKind::Private {
            return Ok(Self::Private(read_private(
                data, format, encoding, passphrase,
            )?));
        }
        match read_public(data, format, encoding) {
            Ok(k) => Ok(Self::Public(k)),
            Err(e) if format == Format::Der && encoding == Some(Encoding::Spki) => {
                Err(KeyError::OpenSsl(e))
            }
            Err(_) => Self::Private(read_private(data, format, encoding, passphrase)?).to_public(),
        }
    }
}
