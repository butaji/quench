//! The `Crypto` and `SubtleCrypto` objects, their receivers, the SubtleCrypto method table,
//! and the realm's WebCrypto constructors.

use super::*;
use crate::modules::event_target_shared_vm::{
    Attrs, FunctionName, Key, Member, Method, MethodData, install_members,
};

/// `crypto` must be the realm's `Crypto` receiver for its methods to run.
fn require_crypto(c: &mut Context<'_>, this: RootId) -> Result<(), RootedError> {
    let crypto = webcrypto(c)?;
    if c.strict_equal_rooted(this, crypto)? {
        Ok(())
    } else {
        Err(errors::throw(c, CryptoError::InvalidThis("Crypto")))
    }
}

/// `crypto.subtle`.
pub(crate) fn subtle(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    require_crypto(c, this)?;
    subtle_instance(c)
}

/// The one `SubtleCrypto` object of the realm, made on first use.
pub(super) fn subtle_instance(c: &mut Context<'_>) -> Outcome {
    let crypto = webcrypto(c)?;
    if let Some(subtle) = private_slots::read(c, crypto, "\0crypto:subtle")? {
        return Ok(subtle);
    }
    let constructor = class(c, Class::SubtleCrypto)?;
    let prototype = get(c, constructor, "prototype")?;
    let subtle = c.object_rooted()?;
    c.set_prototype_rooted(subtle, prototype)?;
    private_slots::write(c, crypto, "\0crypto:subtle", subtle)?;
    Ok(subtle)
}

/// `crypto.getRandomValues(typedArray)`.
pub(crate) fn get_random_values(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    require_crypto(c, this)?;
    let array = arg(c, args, 0);
    random::random_values(c, array)
}

/// `crypto.randomUUID()`.
pub(crate) fn random_uuid(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    require_crypto(c, this)?;
    random::random_uuid(c, this, &[])
}

/// The `Crypto` instance.
pub(crate) fn create_crypto(c: &mut Context<'_>) -> Outcome {
    let constructor = class(c, Class::Crypto)?;
    let prototype = get(c, constructor, "prototype")?;
    let crypto = c.object_rooted()?;
    c.set_prototype_rooted(crypto, prototype)?;
    Ok(crypto)
}

/// The SubtleCrypto methods: `(name, operation, required arguments)`.
pub(super) const SUBTLE_METHODS: [(&str, crate::host::shared_vm::MarkedOperation, usize); 12] = [
    (
        "encrypt",
        crate::host::shared_vm::marked_operation!("cryptoSubtleEncrypt"),
        3,
    ),
    (
        "decrypt",
        crate::host::shared_vm::marked_operation!("cryptoSubtleDecrypt"),
        3,
    ),
    (
        "sign",
        crate::host::shared_vm::marked_operation!("cryptoSubtleSign"),
        3,
    ),
    (
        "verify",
        crate::host::shared_vm::marked_operation!("cryptoSubtleVerify"),
        4,
    ),
    (
        "digest",
        crate::host::shared_vm::marked_operation!("cryptoSubtleDigest"),
        2,
    ),
    (
        "generateKey",
        crate::host::shared_vm::marked_operation!("cryptoSubtleGenerateKey"),
        3,
    ),
    (
        "deriveKey",
        crate::host::shared_vm::marked_operation!("cryptoSubtleDeriveKey"),
        5,
    ),
    (
        "deriveBits",
        crate::host::shared_vm::marked_operation!("cryptoSubtleDeriveBits"),
        2,
    ),
    (
        "importKey",
        crate::host::shared_vm::marked_operation!("cryptoSubtleImportKey"),
        5,
    ),
    (
        "exportKey",
        crate::host::shared_vm::marked_operation!("cryptoSubtleExportKey"),
        2,
    ),
    (
        "wrapKey",
        crate::host::shared_vm::marked_operation!("cryptoSubtleWrapKey"),
        4,
    ),
    (
        "unwrapKey",
        crate::host::shared_vm::marked_operation!("cryptoSubtleUnwrapKey"),
        7,
    ),
];

/// The three WebCrypto constructors of the realm, in the order they are made.
pub(crate) fn build(c: &mut Context<'_>) -> Result<Vec<(Class, RootId)>, RootedError> {
    let crypto = build_crypto(c)?;
    let subtle = build_subtle_crypto(c)?;
    let key = build_crypto_key(c)?;
    Ok(vec![
        (Class::Crypto, crypto),
        (Class::SubtleCrypto, subtle),
        (Class::CryptoKey, key),
    ])
}

fn build_crypto(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let crypto = c.host_constructor_named(
        crate::host::shared_vm::operation!("cryptoWebIllegalConstructor"),
        "Crypto",
    )?;
    let prototype = get(c, crypto, "prototype")?;
    define_getters(
        c,
        prototype,
        &[(
            "subtle",
            crate::host::shared_vm::marked_operation!("cryptoWebSubtle"),
        )],
        Members::Assigned,
    )?;
    define_methods(
        c,
        prototype,
        &[
            (
                "getRandomValues",
                crate::host::shared_vm::marked_operation!("cryptoWebGetRandomValues"),
            ),
            (
                "randomUUID",
                crate::host::shared_vm::marked_operation!("cryptoWebRandomUuid"),
            ),
        ],
        Members::Assigned,
    )?;
    to_string_tag(c, prototype, "Crypto")?;
    Ok(crypto)
}

fn build_subtle_crypto(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let subtle = c.host_constructor_named(
        crate::host::shared_vm::operation!("cryptoWebIllegalConstructor"),
        "SubtleCrypto",
    )?;
    let prototype = get(c, subtle, "prototype")?;
    let methods: Vec<(&str, crate::host::shared_vm::MarkedOperation)> = SUBTLE_METHODS
        .iter()
        .map(|(name, operation, _)| (*name, *operation))
        .collect();
    define_methods(c, prototype, &methods, Members::Assigned)?;
    to_string_tag(c, prototype, "SubtleCrypto")?;
    Ok(subtle)
}

fn build_crypto_key(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let key = c.host_constructor_named(
        crate::host::shared_vm::operation!("cryptoWebIllegalConstructor"),
        "CryptoKey",
    )?;
    let prototype = get(c, key, "prototype")?;
    define_getters(
        c,
        prototype,
        &[
            (
                "type",
                crate::host::shared_vm::marked_operation!("cryptoKeyType"),
            ),
            (
                "extractable",
                crate::host::shared_vm::marked_operation!("cryptoKeyExtractable"),
            ),
            (
                "algorithm",
                crate::host::shared_vm::marked_operation!("cryptoKeyAlgorithm"),
            ),
            (
                "usages",
                crate::host::shared_vm::marked_operation!("cryptoKeyUsages"),
            ),
        ],
        Members::Assigned,
    )?;
    to_string_tag(c, prototype, "CryptoKey")?;
    define_key_inspect(c, prototype)?;
    Ok(key)
}

/// `CryptoKey.prototype[util.inspect.custom]`.
fn define_key_inspect(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    let global = c.global_root()?;
    let symbol = get(c, global, "Symbol")?;
    let name = c.string_rooted("nodejs.util.inspect.custom");
    let custom = call_method(c, symbol, "for", &[name])?;
    let inspect = Member::Method(
        Method::keyed(
            Key::Rooted(custom),
            crate::host::shared_vm::marked_operation!("cryptoKeyInspect"),
            MethodData::Plain,
        )
        .with_function_name(FunctionName::Exact("[nodejs.util.inspect.custom]")),
    );
    install_members(c, prototype, &[inspect], Attrs::HIDDEN, &[])?;
    Ok(())
}
