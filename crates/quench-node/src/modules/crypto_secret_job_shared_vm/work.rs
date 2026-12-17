//! The work a native crypto job's worker runs: each request becomes one computation.
use super::requests::*;
use super::*;

/// The native work of a request whose inputs may come from the job record, else its own.
pub(super) fn native_work(
    c: &mut Context<'_>,
    record: RootId,
    request: NativeRequest,
) -> Result<Work, RootedError> {
    match request {
        NativeRequest::Recorded(request) => recorded_work(c, record, request),
        NativeRequest::Plain(request) => Ok(plain_work(request)),
    }
}

/// The work of a request whose inputs may come from the job record.
fn recorded_work(
    c: &mut Context<'_>,
    record: RootId,
    request: RecordedRequest,
) -> Result<Work, RootedError> {
    match request {
        RecordedRequest::Pbkdf2(request) => pbkdf2_work(c, record, request),
        RecordedRequest::Hash(request) => hash_work(c, record, request),
        RecordedRequest::Hkdf(request) => hkdf_work(c, record, request),
        RecordedRequest::Sign(request) => sign_work(c, record, request),
    }
}

fn request_bytes(c: &mut Context<'_>, record: RootId, name: &str) -> Result<Vec<u8>, RootedError> {
    let value = get(c, record, name)?;
    c.bytes_prefix_rooted(value, usize::MAX)
        .ok_or_else(|| fail(c, "Crypto job input is detached"))
}
/// The work of a request that carries all its inputs.
fn plain_work(request: PlainRequest) -> Work {
    match request {
        PlainRequest::Random(size) => random_work(size),
        PlainRequest::Aes(request) => aes_work(request),
        PlainRequest::Argon2(request) => argon2_work(request),
        PlainRequest::RsaCipher(request) => rsa_cipher_work(request),
        PlainRequest::DhBits(request) => dh_bits_work(request),
        PlainRequest::Hmac(request) => hmac_work(request),
        PlainRequest::Kmac(request) => kmac_work(request),
        PlainRequest::Kem(request) => kem_work(request),
        PlainRequest::KeyPair(request) => key_pair_work(request),
    }
}
fn random_work(size: usize) -> Work {
    Box::new(move || -> Outcome {
        let mut bytes = Material::new(vec![0; size]);
        openssl::rand::rand_bytes(&mut bytes).map_err(Failure::Crypto)?;
        Ok(Output::Random(bytes))
    })
}
fn aes_work(request: AesRequest) -> Work {
    Box::new(move || {
        super::aes::aes_cipher(request)
            .map(Output::Cipher)
            .map_err(Failure::Cipher)
    })
}
fn argon2_work(request: Argon2Request) -> Work {
    Box::new(move || {
        super::super::crypto_argon2::derive(
            request.algorithm,
            &request.message,
            &request.nonce,
            request.parallelism,
            request.tag_length,
            request.memory,
            request.passes,
            &request.secret,
            &request.associated_data,
        )
        .map(Output::Derived)
        .map_err(Failure::Argon2)
    })
}
fn pbkdf2_work(
    c: &mut Context<'_>,
    record: RootId,
    mut request: Pbkdf2Request,
) -> Result<Work, RootedError> {
    let password = match request.password.take() {
        Some(bytes) => bytes,
        None => std::sync::Arc::new(Material::new(request_bytes(c, record, "password")?)),
    };
    let salt = match request.salt.take() {
        Some(bytes) => bytes,
        None => request_bytes(c, record, "salt")?,
    };
    let work: Work = Box::new(move || {
        super::super::crypto_pbkdf2::derive(
            &request.digest,
            &password,
            &salt,
            request.iterations,
            request.length,
        )
        .map(Output::Derived)
        .map_err(Failure::Pbkdf2)
    });
    Ok(work)
}
fn hash_work(
    c: &mut Context<'_>,
    record: RootId,
    mut hash: HashRequest,
) -> Result<Work, RootedError> {
    let input = match hash.input.take() {
        Some(input) => input,
        None => request_bytes(c, record, "data")?,
    };
    let work: Work = Box::new(move || {
        hash.digest
            .hash(&input, hash.output_length)
            .map(Output::Digest)
            .map_err(Failure::Digest)
    });
    Ok(work)
}
fn hkdf_work(
    c: &mut Context<'_>,
    record: RootId,
    mut hkdf: HkdfRequest,
) -> Result<Work, RootedError> {
    let key = match hkdf.key.take() {
        Some(key) => key,
        None => std::sync::Arc::new(Material::new(request_bytes(c, record, "key")?)),
    };
    let salt = match hkdf.salt.take() {
        Some(salt) => salt,
        None => request_bytes(c, record, "salt")?,
    };
    let info = match hkdf.info.take() {
        Some(info) => info,
        None => request_bytes(c, record, "info")?,
    };
    let work: Work = Box::new(move || {
        super::super::crypto_hkdf::derive(&hkdf.digest, &key, &salt, &info, hkdf.length)
            .map(Output::Derived)
            .map_err(Failure::Hkdf)
    });
    Ok(work)
}
fn sign_work(
    c: &mut Context<'_>,
    record: RootId,
    mut sign: super::super::crypto_signature_request::Request,
) -> Result<Work, RootedError> {
    let data = match sign.data.take() {
        Some(data) => data,
        None => request_bytes(c, record, "data")?,
    };
    let signature = if sign.verify {
        match sign.signature.take() {
            Some(bytes) => bytes,
            None => request_bytes(c, record, "signature")?,
        }
    } else {
        Vec::new()
    };
    if sign.context.is_none() {
        let root = get(c, record, "context")?;
        sign.context = c.bytes_prefix_rooted(root, usize::MAX);
    }
    let work: Work = Box::new(move || -> Outcome {
        if sign.context.as_ref().is_some_and(|bytes| !bytes.is_empty())
            && !super::super::crypto_signature_request::supports_context(&sign.key)
        {
            return Err(Failure::Sign(
                super::super::crypto_asymmetric::KeyError::Unsupported(
                    "Context parameter is unsupported",
                ),
            ));
        }
        sign.run(data, signature)
            .map(Output::Signature)
            .map_err(Failure::Sign)
    });
    Ok(work)
}
fn rsa_cipher_work(request: RsaCipherRequest) -> Work {
    Box::new(move || {
        let operation = if request.encrypt {
            super::super::crypto_asymmetric_operations::RsaOperation::PublicEncrypt
        } else {
            super::super::crypto_asymmetric_operations::RsaOperation::PrivateDecrypt
        };
        let options = super::super::crypto_asymmetric_operations::RsaOptions {
            padding: openssl::rsa::Padding::PKCS1_OAEP,
            digest: Some(&request.digest),
            mgf1_digest: Some(&request.digest),
            label: (!request.label.is_empty()).then_some(request.label.as_slice()),
        };
        super::super::crypto_asymmetric_operations::rsa(
            &request.key,
            operation,
            &request.data,
            &options,
        )
        .map(Output::Cipher)
        .map_err(Failure::RsaCipher)
    })
}
fn dh_bits_work(request: DhBitsRequest) -> Work {
    Box::new(move || -> Outcome {
        let private_key = request
            .private_key
            .private_ref()
            .ok_or_else(|| Failure::DhBits(openssl::error::ErrorStack::get()))?;
        let mut derive = openssl::derive::Deriver::new(private_key).map_err(Failure::DhBits)?;
        derive
            .set_peer(request.public_key.public_ref())
            .map_err(Failure::DhBits)?;
        let secret = derive.derive_to_vec().map_err(Failure::DhBits)?;
        Ok(Output::Derived(Material::new(secret)))
    })
}
fn hmac_work(request: HmacRequest) -> Work {
    Box::new(move || -> Outcome {
        let mac = request
            .digest
            .hmac(&request.key, &request.data)
            .map_err(Failure::Hmac)?;
        let output = if let Some(expected) = request.signature {
            let valid = !mac.is_empty()
                && mac.len() == expected.len()
                && openssl::memcmp::eq(&mac, &expected);
            super::super::crypto_signature_request::Output::Verified(valid)
        } else {
            super::super::crypto_signature_request::Output::Signature(mac)
        };
        Ok(Output::Signature(output))
    })
}
fn kmac_work(request: super::kmac_request::Request) -> Work {
    Box::new(move || request.run().map(Output::Signature).map_err(Failure::Kmac))
}
fn kem_work(request: super::kem_request::Request) -> Work {
    let decapsulation = request.is_decapsulation();
    Box::new(move || {
        request
            .run()
            .map(Output::Kem)
            .map_err(|_| Failure::Kem { decapsulation })
    })
}
fn key_pair_work(request: super::super::crypto_keypair_request::Request) -> Work {
    Box::new(move || request.run().map(Output::KeyPair).map_err(Failure::KeyPair))
}
