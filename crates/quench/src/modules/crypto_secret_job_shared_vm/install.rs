//! Installs the secret-job binding: its shared API object, its job classes and its constants.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use super::*;
use crate::host::shared_vm::operation;

/// The job-mode and WebCrypto cipher constants every build defines.
const GENERIC_CONSTANTS: [(&str, u32); 5] = [
    ("kCryptoJobAsync", ASYNC),
    ("kCryptoJobSync", SYNC),
    ("kCryptoJobWebCrypto", WEBCRYPTO),
    ("kWebCryptoCipherEncrypt", 0),
    ("kWebCryptoCipherDecrypt", 1),
];
#[cfg(quench_openssl_provider)]
const ARGON2_TYPES: [(&str, u32); 3] = [
    ("kTypeArgon2d", 0),
    ("kTypeArgon2i", 1),
    ("kTypeArgon2id", super::kdf::ARGON2_ID),
];
#[cfg(quench_openssl_provider)]
const KEY_PAIR_VARIANTS: [(&str, u32); 5] = [
    ("kKeyVariantRSA_SSA_PKCS1_v1_5", 0),
    ("kKeyVariantRSA_PSS", 1),
    ("kKeyVariantRSA_OAEP", super::asymmetric::RSA_OAEP_VARIANT),
    ("OPENSSL_EC_NAMED_CURVE", 1),
    ("OPENSSL_EC_EXPLICIT_CURVE", 0),
];
#[cfg(quench_openssl_provider)]
const AES_KEY_VARIANTS: [(&str, u32); 15] = [
    ("kKeyVariantAES_CTR_128", 0),
    ("kKeyVariantAES_CTR_192", 1),
    ("kKeyVariantAES_CTR_256", 2),
    ("kKeyVariantAES_CBC_128", 3),
    ("kKeyVariantAES_CBC_192", 4),
    ("kKeyVariantAES_CBC_256", 5),
    ("kKeyVariantAES_GCM_128", 6),
    ("kKeyVariantAES_GCM_192", 7),
    ("kKeyVariantAES_GCM_256", 8),
    ("kKeyVariantAES_KW_128", 9),
    ("kKeyVariantAES_KW_192", 10),
    ("kKeyVariantAES_KW_256", 11),
    ("kKeyVariantAES_OCB_128", 12),
    ("kKeyVariantAES_OCB_192", 13),
    ("kKeyVariantAES_OCB_256", 14),
];

pub(crate) fn install(c: &mut Context<'_>, binding: RootId) -> Result<(), RootedError> {
    api(c)?;
    install_job_class(
        c,
        binding,
        "SecretKeyGenJob",
        operation!("cryptoSecretJobNew"),
    )?;
    #[cfg(quench_openssl_provider)]
    install_cipher_jobs(c, binding)?;
    #[cfg(quench_openssl_provider)]
    install_signing_jobs(c, binding)?;
    #[cfg(quench_openssl_provider)]
    install_key_pair_jobs(c, binding)?;
    define_constants(c, binding, &GENERIC_CONSTANTS)?;
    #[cfg(quench_openssl_provider)]
    define_constants(c, binding, &AES_KEY_VARIANTS)?;
    Ok(())
}
/// The jobs' shared API (their `WeakMap` of records and the intrinsics a job uses), built once.
pub(super) fn install_api(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let api = c.with_startup_intrinsics(|c| {
        let global = c.global_root()?;
        let wm = get(c, global, "WeakMap")?;
        let map = c.construct_rooted(wm, wm, &[])?;
        let proto = get(c, wm, "prototype")?;
        let setter = get(c, proto, "set")?;
        let api = c.null_object_rooted()?;
        install_members(
            c,
            api,
            &[
                Member::Data(Key::Name("jobs"), DataValue::Capture(0)),
                Member::Data(Key::Name("set"), DataValue::Capture(1)),
            ],
            Attrs::ENUMERABLE,
            &[map, setter],
        )?;
        for name in ["Promise", "DOMException"] {
            let ctor = get(c, global, name)?;
            {
                let member_key = c.string_rooted(name);
                install_members(c, api, &[Member::Data(Key::Rooted(member_key), DataValue::Capture(0))], Attrs::ENUMERABLE, &[ctor])?;
            }
        }
        let reflect = get(c, global, "Reflect")?;
        let delete = get(c, reflect, "deleteProperty")?;
        install_members(
            c,
            api,
            &[
                Member::Data(Key::Name("delete"), DataValue::Capture(0)),
            ],
            Attrs::ENUMERABLE,
            &[delete],
        )?;
        Ok(api)
    })?;
    let root = c.retain(api)?;
    node_state(c)
        .borrow_mut()
        .apis
        .builtin_cache
        .insert(CACHE.into(), root);
    Ok(root)
}
/// The digest, cipher, derivation, signing and random job classes, in their installed order.
#[cfg(quench_openssl_provider)]
/// The digest, cipher and derivation job classes, then the Argon2 types when the build has Argon2.
fn install_cipher_jobs(c: &mut Context<'_>, binding: RootId) -> Result<(), RootedError> {
    install_job_class(c, binding, "HashJob", operation!("cryptoHashJobNew"))?;
    install_job_class(c, binding, "AESCipherJob", operation!("cryptoAesJobNew"))?;
    install_job_class(
        c,
        binding,
        "ChaCha20Poly1305CipherJob",
        operation!("cryptoChaChaJobNew"),
    )?;
    install_job_class(
        c,
        binding,
        "RSACipherJob",
        operation!("cryptoRsaCipherJobNew"),
    )?;
    install_job_class(c, binding, "DHBitsJob", operation!("cryptoDhBitsJobNew"))?;
    install_job_class(c, binding, "HKDFJob", operation!("cryptoHkdfJobNew"))?;
    install_job_class(c, binding, "PBKDF2Job", operation!("cryptoPbkdf2JobNew"))?;
    if super::super::crypto_argon2::available() {
        install_job_class(c, binding, "Argon2Job", operation!("cryptoArgon2JobNew"))?;
        define_constants(c, binding, &ARGON2_TYPES)?;
    }
    Ok(())
}
/// The signing, MAC, KEM and random job classes, then the signature constants.
fn install_signing_jobs(c: &mut Context<'_>, binding: RootId) -> Result<(), RootedError> {
    install_job_class(c, binding, "SignJob", operation!("cryptoSignJobNew"))?;
    install_job_class(c, binding, "HmacJob", operation!("cryptoHmacJobNew"))?;
    install_job_class(c, binding, "KmacJob", operation!("cryptoKmacJobNew"))?;
    install_job_class(
        c,
        binding,
        "KEMEncapsulateJob",
        operation!("cryptoKemEncapsulateJobNew"),
    )?;
    install_job_class(
        c,
        binding,
        "KEMDecapsulateJob",
        operation!("cryptoKemDecapsulateJobNew"),
    )?;
    install_job_class(
        c,
        binding,
        "RandomBytesJob",
        operation!("cryptoRandomJobNew"),
    )?;
    define_constants(
        c,
        binding,
        super::super::crypto_signature_request::CONSTANTS,
    )
}
/// The key-pair generation job classes and their key variant constants.
#[cfg(quench_openssl_provider)]
fn install_key_pair_jobs(c: &mut Context<'_>, binding: RootId) -> Result<(), RootedError> {
    use crate::host::shared_vm::marked_operation;
    for (name, marked) in [
        (
            "RsaKeyPairGenJob",
            marked_operation!("cryptoRsaKeyPairJobNew"),
        ),
        (
            "EcKeyPairGenJob",
            marked_operation!("cryptoEcKeyPairJobNew"),
        ),
        (
            "DsaKeyPairGenJob",
            marked_operation!("cryptoDsaKeyPairJobNew"),
        ),
        (
            "DhKeyPairGenJob",
            marked_operation!("cryptoDhKeyPairJobNew"),
        ),
        (
            "NamedKeyPairGenJob",
            marked_operation!("cryptoNamedKeyPairJobNew"),
        ),
    ] {
        install_job_class(c, binding, name, marked.id())?;
    }
    define_constants(c, binding, &KEY_PAIR_VARIANTS)
}
fn define_constants(
    c: &mut Context<'_>,
    binding: RootId,
    table: &[(&str, u32)],
) -> Result<(), RootedError> {
    for &(name, value) in table {
        let value = c.number(f64::from(value));
        {
            let member_key = c.string_rooted(name);
            install_members(c, binding, &[Member::Data(Key::Rooted(member_key), DataValue::Capture(0))], Attrs::ENUMERABLE, &[value])?;
        }
    }
    Ok(())
}
fn install_job_class(
    c: &mut Context<'_>,
    binding: RootId,
    name: &str,
    operation: quench_runtime::HostFunctionId,
) -> Result<(), RootedError> {
    let constructor = c.host_constructor(operation)?;
    let key = c.string_rooted("name");
    let name_value = c.string_rooted(name);
    install_members(
        c,
        constructor,
        &[
            Member::Data(Key::Rooted(key), DataValue::Capture(0)),
        ],
        Attrs::CONFIGURABLE,
        &[name_value],
    )?;
    let key = c.string_rooted("length");
    let zero = c.number(0.0);
    install_members(
        c,
        constructor,
        &[
            Member::Data(Key::Rooted(key), DataValue::Capture(0)),
        ],
        Attrs::CONFIGURABLE,
        &[zero],
    )?;
    let prototype = get(c, constructor, "prototype")?;
    // V8 gives each job class its own wrapper; the shared native operation is
    // authoritative while method identity remains constructor-specific.
    let run = c.host_function_named(operation!("cryptoSecretJobRun"), "run")?;
    install_members(
        c,
        prototype,
        &[
            Member::Data(Key::Name("run"), DataValue::Capture(0)),
        ],
        Attrs::ENUMERABLE,
        &[run],
    )?;
    {
        let member_key = c.string_rooted(name);
        install_members(c, binding, &[Member::Data(Key::Rooted(member_key), DataValue::Capture(0))], Attrs::ENUMERABLE, &[constructor])
    }
}
