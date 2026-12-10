//! The host operations of crypto, by module.

/// Appends this part's families to the catalog and passes it to the next part.
macro_rules! crypto {
    ($next:ident $(, $rest:ident)*; $($done:tt)*) => { $next! { $($rest),*; $($done)*
    family crate::modules::crypto_node {
        method "cryptoGlobalInitialize" (0) => binding::install_global_operation,
        #[cfg(quench_openssl_provider)]
        method "cryptoStructuredClone" (1) => clone::structured_clone,
        #[cfg(quench_openssl_provider)]
        method "cryptoPublicDecrypt" (2) => sign::public_decrypt,
        #[cfg(quench_openssl_provider)]
        method "cryptoPublicEncrypt" (2) => sign::public_encrypt,
        #[cfg(quench_openssl_provider)]
        method "get crypto" (0) => webcrypto_getter,
        #[cfg(quench_openssl_provider)]
        method "cryptoCheckPrime" (1) => random::check_prime,
        #[cfg(quench_openssl_provider)]
        method "cryptoCheckPrimeSync" (1) => random::check_prime_sync,
        #[cfg(quench_openssl_provider)]
        method "cryptoCreateCipheriv" (4) => cipher::create_cipheriv,
        #[cfg(quench_openssl_provider)]
        method "cryptoCreateDecipheriv" (4) => cipher::create_decipheriv,
        #[cfg(quench_openssl_provider)]
        method "cryptoCreateDiffieHellman" (4) => dh::create_diffie_hellman,
        #[cfg(quench_openssl_provider)]
        method "cryptoCreateDiffieHellmanGroup" (1) => dh::create_diffie_hellman_group,
        #[cfg(quench_openssl_provider)]
        method "cryptoCreateEcdh" (1) => dh::create_ecdh,
        #[cfg(quench_openssl_provider)]
        method "cryptoCreatePrivateKey" (1) => keys::create_private_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoCreatePublicKey" (1) => keys::create_public_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoCreateSecretKey" (2) => keys::create_secret_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoIsKeyObject" (1) => keys::is_key_object,
        #[cfg(quench_openssl_provider)]
        method "cryptoIsCryptoKey" (1) => web::is_crypto_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoCreateSign" (2) => sign::create_sign,
        #[cfg(quench_openssl_provider)]
        method "cryptoCreateVerify" (2) => sign::create_verify,
        #[cfg(quench_openssl_provider)]
        method "cryptoDiffieHellmanStateless" (1) => dh::stateless,
        #[cfg(quench_openssl_provider)]
        method "cryptoGeneratePrime" (3) => random::generate_prime,
        #[cfg(quench_openssl_provider)]
        method "cryptoGeneratePrimeSync" (1) => random::generate_prime_sync,
        #[cfg(quench_openssl_provider)]
        method "cryptoGetCiphers" (0) => cipher::get_ciphers,
        #[cfg(quench_openssl_provider)]
        method "cryptoGetCipherInfo" (2) => cipher::get_cipher_info,
        #[cfg(quench_openssl_provider)]
        method "cryptoGetCurves" (0) => dh::get_curves,
        #[cfg(quench_openssl_provider)]
        method "cryptoGetHashes" (0) => hash::get_hashes,
        #[cfg(quench_openssl_provider)]
        method "cryptoHkdfAsync" (6) => kdf::hkdf,
        #[cfg(quench_openssl_provider)]
        method "cryptoHkdfSync" (5) => kdf::hkdf_sync,
        #[cfg(quench_openssl_provider)]
        method "cryptoPbkdf2Async" (6) => kdf::pbkdf2,
        #[cfg(quench_openssl_provider)]
        method "cryptoPbkdf2Sync" (5) => kdf::pbkdf2_sync,
        #[cfg(quench_openssl_provider)]
        method "cryptoGenerateKeyPair" (3) => keys::generate_key_pair,
        #[cfg(quench_openssl_provider)]
        method "cryptoGenerateKeyPairSync" (2) => keys::generate_key_pair_sync,
        #[cfg(quench_openssl_provider)]
        method "cryptoGenerateKey" (3) => keys::generate_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoGenerateKeySync" (2) => keys::generate_key_sync,
        #[cfg(quench_openssl_provider)]
        method "cryptoPrivateDecrypt" (2) => sign::private_decrypt,
        #[cfg(quench_openssl_provider)]
        method "cryptoPrivateEncrypt" (2) => sign::private_encrypt,
        #[cfg(quench_openssl_provider)]
        method "cryptoRandomBytesApi" (2) => random::random_bytes,
        #[cfg(quench_openssl_provider)]
        method "cryptoRandomFill" (4) => random::random_fill,
        #[cfg(quench_openssl_provider)]
        method "cryptoRandomFillSync" (1) => random::random_fill_sync,
        #[cfg(quench_openssl_provider)]
        method "cryptoRandomInt" (3) => random::random_int,
        #[cfg(quench_openssl_provider)]
        method "cryptoRandomUuid" (1) => random::random_uuid,
        #[cfg(quench_openssl_provider)]
        method "cryptoScryptAsync" (4) => kdf::scrypt,
        #[cfg(quench_openssl_provider)]
        method "cryptoScryptSync" (3) => kdf::scrypt_sync,
        #[cfg(quench_openssl_provider)]
        method "cryptoSignOneShot" (4) => sign::sign_one_shot,
        #[cfg(quench_openssl_provider)]
        method "cryptoSetEngineApi" (2) => set_engine,
        #[cfg(quench_openssl_provider)]
        method "cryptoTimingSafeEqual" (0) => random::timing_safe_equal,
        #[cfg(quench_openssl_provider)]
        method "cryptoGetFips" (0) => get_fips,
        #[cfg(quench_openssl_provider)]
        method "cryptoSetFips" (1) => set_fips,
        #[cfg(quench_openssl_provider)]
        method "cryptoVerifyOneShot" (5) => sign::verify_one_shot,
        #[cfg(quench_openssl_provider)]
        method "cryptoSecureHeapUsed" (0) => secure_heap_used,
        #[cfg(quench_openssl_provider)]
        method "cryptoAliasGet" (0) => alias_get,
        #[cfg(quench_openssl_provider)]
        method "cryptoAliasSet" (1) => alias_set,
        #[cfg(quench_openssl_provider)]
        method "cryptoWebcryptoGetter" (0) => webcrypto_getter,
        #[cfg(quench_openssl_provider)]
        method "cryptoSubtleGetter" (0) => subtle_getter,
        #[cfg(quench_openssl_provider)]
        method "cryptoGetRandomValuesGetter" (0) => get_random_values_getter,
        #[cfg(quench_openssl_provider)]
        method "cryptoGetRandomValuesUnbound" (1) => random::get_random_values_unbound,
        #[cfg(quench_openssl_provider)]
        method "cryptoWebClassGlobals" (0) => web_class_globals,
        #[cfg(quench_openssl_provider)]
        method "cryptoCipheriv" (4) => cipher::cipheriv,
        #[cfg(quench_openssl_provider)]
        method "cryptoDecipheriv" (4) => cipher::decipheriv,
        #[cfg(quench_openssl_provider)]
        method "cryptoCipherTransform" (3) => cipher::transform,
        #[cfg(quench_openssl_provider)]
        method "cryptoCipherFlush" (1) => cipher::flush,
        #[cfg(quench_openssl_provider)]
        method "cryptoCipherUpdate" (3) => cipher::update,
        #[cfg(quench_openssl_provider)]
        method "cryptoCipherFinal" (1) => cipher::final_,
        #[cfg(quench_openssl_provider)]
        method "cryptoCipherSetAutoPadding" (1) => cipher::set_auto_padding,
        #[cfg(quench_openssl_provider)]
        method "cryptoCipherGetAuthTag" (0) => cipher::get_auth_tag,
        #[cfg(quench_openssl_provider)]
        method "cryptoCipherSetAuthTag" (2) => cipher::set_auth_tag,
        #[cfg(quench_openssl_provider)]
        method "cryptoCipherSetAad" (2) => cipher::set_aad,
        #[cfg(quench_openssl_provider)]
        method "cryptoSignConstructor" (2) => sign::sign_constructor,
        #[cfg(quench_openssl_provider)]
        method "cryptoVerifyConstructor" (2) => sign::verify_constructor,
        #[cfg(quench_openssl_provider)]
        method "cryptoSignWrite" (3) => sign::write,
        #[cfg(quench_openssl_provider)]
        method "cryptoSignUpdate" (2) => sign::update,
        #[cfg(quench_openssl_provider)]
        method "cryptoSignSign" (2) => sign::sign,
        #[cfg(quench_openssl_provider)]
        method "cryptoVerifyVerify" (3) => sign::verify,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyObjectConstructor" (2) => keys::constructor,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyObjectType" (0) => keys::get_type,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyObjectEquals" (1) => keys::equals,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyObjectFrom" (1) => keys::from,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyObjectSymmetricKeySize" (0) => keys::symmetric_key_size,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyObjectExportSecret" (1) => keys::export_secret,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyObjectExportAsymmetric" (1) => keys::export_asymmetric,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyObjectToCryptoKey" (3) => keys::to_crypto_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyObjectAsymmetricKeyType" (0) => keys::asymmetric_key_type,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyObjectAsymmetricKeyDetails" (0) => keys::asymmetric_key_details,
        #[cfg(quench_openssl_provider)]
        method "cryptoEcdhConstructor" (1) => dh::ecdh_constructor,
        #[cfg(quench_openssl_provider)]
        method "cryptoEcdhComputeSecret" (3) => dh::ecdh_compute_secret,
        #[cfg(quench_openssl_provider)]
        method "cryptoEcdhSetPrivateKey" (2) => dh::ecdh_set_private_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoEcdhSetPublicKey" (2) => dh::ecdh_set_public_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoEcdhGetPrivateKey" (1) => dh::ecdh_get_private_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoEcdhGenerateKeys" (2) => dh::ecdh_generate_keys,
        #[cfg(quench_openssl_provider)]
        method "cryptoEcdhGetPublicKey" (2) => dh::ecdh_get_public_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoEcdhConvertKey" (5) => dh::ecdh_convert_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoDiffieHellmanConstructor" (4) => dh::diffie_hellman_constructor,
        #[cfg(quench_openssl_provider)]
        method "cryptoDiffieHellmanGroupConstructor" (1) => dh::diffie_hellman_group_constructor,
        #[cfg(quench_openssl_provider)]
        method "cryptoDhGenerateKeys" (1) => dh::dh_generate_keys,
        #[cfg(quench_openssl_provider)]
        method "cryptoDhComputeSecret" (3) => dh::dh_compute_secret,
        #[cfg(quench_openssl_provider)]
        method "cryptoDhGetPrime" (1) => dh::dh_get_prime,
        #[cfg(quench_openssl_provider)]
        method "cryptoDhGetGenerator" (1) => dh::dh_get_generator,
        #[cfg(quench_openssl_provider)]
        method "cryptoDhGetPublicKey" (1) => dh::dh_get_public_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoDhGetPrivateKey" (1) => dh::dh_get_private_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoDhSetPublicKey" (2) => dh::dh_set_public_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoDhSetPrivateKey" (2) => dh::dh_set_private_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoX509Constructor" (1) => x509::constructor,
        #[cfg(quench_openssl_provider)]
        method "cryptoX509Field" (0) => x509::field,
        #[cfg(quench_openssl_provider)]
        method "cryptoX509ToString" (0) => x509::to_string,
        #[cfg(quench_openssl_provider)]
        method "cryptoX509CheckHostApi" (2) => x509::check_host,
        #[cfg(quench_openssl_provider)]
        method "cryptoX509CheckEmail" (2) => x509::check_email,
        #[cfg(quench_openssl_provider)]
        method "cryptoX509CheckIp" (2) => x509::check_ip,
        #[cfg(quench_openssl_provider)]
        method "cryptoX509CheckIssued" (1) => x509::check_issued,
        #[cfg(quench_openssl_provider)]
        method "cryptoX509CheckPrivateKey" (1) => x509::check_private_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoX509Verify" (1) => x509::verify,
        #[cfg(quench_openssl_provider)]
        method "cryptoX509ToLegacyObject" (0) => x509::to_legacy_object,
        #[cfg(quench_openssl_provider)]
        method "cryptoCertificate" (0) => x509::certificate_constructor,
        #[cfg(quench_openssl_provider)]
        method "cryptoSpkacVerify" (2) => x509::verify_spkac,
        #[cfg(quench_openssl_provider)]
        method "cryptoSpkacExportPublicKey" (2) => x509::spkac_public_key_pem,
        #[cfg(quench_openssl_provider)]
        method "cryptoSpkacExportChallenge" (2) => x509::spkac_challenge,
        #[cfg(quench_openssl_provider)]
        method "cryptoWebIllegalConstructor" (0) => web::illegal_constructor,
        #[cfg(quench_openssl_provider)]
        method "cryptoWebSubtle" (0) => web::subtle,
        #[cfg(quench_openssl_provider)]
        method "cryptoWebGetRandomValues" (1) => web::get_random_values,
        #[cfg(quench_openssl_provider)]
        method "cryptoWebRandomUuid" (0) => web::random_uuid,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyType" (0) => web::key_type,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyExtractable" (0) => web::key_extractable,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyAlgorithm" (0) => web::key_algorithm,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyUsages" (0) => web::key_usages,
        #[cfg(quench_openssl_provider)]
        method "cryptoKeyInspect" (2) => web::key_inspect,
        #[cfg(quench_openssl_provider)]
        method "cryptoSubtleEncrypt" (3) => web::subtle_encrypt,
        #[cfg(quench_openssl_provider)]
        method "cryptoSubtleDecrypt" (3) => web::subtle_decrypt,
        #[cfg(quench_openssl_provider)]
        method "cryptoSubtleSign" (3) => web::subtle_sign,
        #[cfg(quench_openssl_provider)]
        method "cryptoSubtleVerify" (4) => web::subtle_verify,
        #[cfg(quench_openssl_provider)]
        method "cryptoSubtleDigest" (2) => web::subtle_digest,
        #[cfg(quench_openssl_provider)]
        method "cryptoSubtleGenerateKey" (3) => web::subtle_generate_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoSubtleDeriveKey" (5) => web::subtle_derive_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoSubtleDeriveBits" (2) => web::subtle_derive_bits,
        #[cfg(quench_openssl_provider)]
        method "cryptoSubtleImportKey" (5) => web::subtle_import_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoSubtleExportKey" (2) => web::subtle_export_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoSubtleWrapKey" (4) => web::subtle_wrap_key,
        #[cfg(quench_openssl_provider)]
        method "cryptoSubtleUnwrapKey" (7) => web::subtle_unwrap_key,
    }
    family crate::modules::crypto_secret_job_shared_vm {
        #[cfg(quench_openssl_provider)]
        method "cryptoHkdfJobNew" (6) => create_hkdf,
        #[cfg(quench_openssl_provider)]
        method "cryptoPbkdf2JobNew" (6) => create_pbkdf2,
        #[cfg(quench_openssl_provider)]
        method "cryptoArgon2JobNew" (10) => create_argon2,
        #[cfg(quench_openssl_provider)]
        method "cryptoHashJobNew" (3) => create_hash,
        #[cfg(quench_openssl_provider)]
        method "cryptoAesJobNew" (8) => create_aes,
        #[cfg(quench_openssl_provider)]
        method "cryptoChaChaJobNew" (6) => create_chacha,
        #[cfg(quench_openssl_provider)]
        method "cryptoRsaCipherJobNew" (7) => create_rsa_cipher,
        #[cfg(quench_openssl_provider)]
        method "cryptoDhBitsJobNew" (11) => create_dh_bits,
        #[cfg(quench_openssl_provider)]
        method "cryptoKmacJobNew" (8) => create_kmac,
        #[cfg(quench_openssl_provider)]
        method "cryptoKemEncapsulateJobNew" (6) => create_kem_encapsulate,
        #[cfg(quench_openssl_provider)]
        method "cryptoKemDecapsulateJobNew" (7) => create_kem_decapsulate,
        #[cfg(quench_openssl_provider)]
        method "cryptoRandomJobNew" (4) => create_random,
        #[cfg(quench_openssl_provider)]
        method "cryptoSignJobNew" (14) => create_sign,
        #[cfg(quench_openssl_provider)]
        method "cryptoHmacJobNew" (6) => create_hmac,
        #[cfg(quench_openssl_provider)]
        method "cryptoRsaKeyPairJobNew" (0) => create_rsa_pair,
        #[cfg(quench_openssl_provider)]
        method "cryptoEcKeyPairJobNew" (0) => create_ec_pair,
        #[cfg(quench_openssl_provider)]
        method "cryptoDsaKeyPairJobNew" (0) => create_dsa_pair,
        #[cfg(quench_openssl_provider)]
        method "cryptoDhKeyPairJobNew" (0) => create_dh_pair,
        #[cfg(quench_openssl_provider)]
        method "cryptoNamedKeyPairJobNew" (0) => create_named_pair,
        #[cfg(quench_openssl_provider)]
        method "cryptoDerivedDone" (2) => derived_done,
        method "cryptoSecretJobNew" (5) => create,
        method "cryptoSecretJobRun" (0) => run,
        method "cryptoSecretJobExecutor" (2) => executor,
        method "cryptoSecretJobPoll" (0) => poll,
        method "cryptoSecretJobComplete" (0) => complete,
    }
    family crate::modules::crypto_hash_shared_vm {
        #[cfg(quench_openssl_provider)]
        method "cryptoNativeHashNew" (0) => create_hash,
        #[cfg(quench_openssl_provider)]
        method "cryptoHashBinding" (0) => binding,
        #[cfg(quench_openssl_provider)]
        method "cryptoNativeHmacNew" (0) => create_hmac,
        #[cfg(quench_openssl_provider)]
        method "cryptoNativeHmacInit" (0) => init_hmac,
        #[cfg(quench_openssl_provider)]
        method "cryptoNativeHashUpdate" (0) => update,
        #[cfg(quench_openssl_provider)]
        method "cryptoNativeHashDigest" (0) => digest,
        #[cfg(quench_openssl_provider)]
        method "cryptoNativeOneShotDigest" (0) => one_shot,
    }
    family crate::modules::crypto_signature_shared_vm {
        #[cfg(quench_openssl_provider)]
        method "cryptoNativeSignatureNew" (0) => new,
        #[cfg(quench_openssl_provider)]
        method "cryptoNativeSignatureInit" (1) => init,
        #[cfg(quench_openssl_provider)]
        method "cryptoNativeSignatureUpdate" (2) => update,
        #[cfg(quench_openssl_provider)]
        method "cryptoNativeSignFinal" (8) => sign,
        #[cfg(quench_openssl_provider)]
        method "cryptoNativeVerifyFinal" (9) => verify,
    }
    family crate::modules::crypto_rsa_shared_vm {
        #[cfg(quench_openssl_provider)]
        method "cryptoRsaNative" (10) => operation,
    }
    family crate::modules::crypto_provider_shared_vm {
        #[cfg(quench_openssl_provider)]
        method "cryptoProviderFacts" (1) => operation,
    }
    family crate::modules::crypto_key_shared_vm {
        method "cryptoKeySlots" (0) => operation,
    }
    family crate::modules::crypto_engine_shared_vm {
        method "cryptoSetEngineBinding" (0) => set_engine_binding,
    }
    family crate::modules::crypto_hash_source_shared_vm {
        #[cfg(quench_openssl_provider)]
        method "cryptoPublicHash" (2) => hash,
        #[cfg(quench_openssl_provider)]
        method "cryptoPublicOneShot" (3) => one_shot,
        #[cfg(quench_openssl_provider)]
        method "cryptoPublicHmac" (3) => hmac,
        #[cfg(quench_openssl_provider)]
        method "cryptoPublicCreateHash" (2) => create_hash,
        #[cfg(quench_openssl_provider)]
        method "cryptoPublicCreateHmac" (3) => create_hmac,
        #[cfg(quench_openssl_provider)]
        method "cryptoPublicHashCopy" (1) => copy,
        #[cfg(quench_openssl_provider)]
        method "cryptoPublicHashUpdate" (2) => update,
        #[cfg(quench_openssl_provider)]
        method "cryptoPublicHashDigest" (1) => hash_digest,
        #[cfg(quench_openssl_provider)]
        method "cryptoPublicHmacDigest" (1) => hmac_digest,
        #[cfg(quench_openssl_provider)]
        method "cryptoPublicHashTransform" (3) => transform,
        #[cfg(quench_openssl_provider)]
        method "cryptoPublicHashFlush" (1) => hash_flush,
        #[cfg(quench_openssl_provider)]
        method "cryptoPublicHmacFlush" (1) => hmac_flush,
    }
    family crate::modules::crypto_lazy_transform {
        #[cfg(quench_openssl_provider)]
        method "cryptoLazyTransform" (1) => construct,
        #[cfg(quench_openssl_provider)]
        method "cryptoLazyStateGet" (0) => get,
        #[cfg(quench_openssl_provider)]
        method "cryptoLazyStateSet" (1) => set,
    }
    } };
}
pub(super) use crypto;
