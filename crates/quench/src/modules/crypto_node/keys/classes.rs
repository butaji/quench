//! The KeyObject class family, and the `internal/crypto/keys` module.

use crate::modules::crypto_node::{
    Class, Members, define_getters, define_methods, exports, subclass, to_string_tag,
};
use crate::modules::js::{Context, Outcome, get, put};
use quench_runtime::{RootId, RootedError};

pub(crate) fn build(c: &mut Context<'_>) -> Result<Vec<(Class, RootId)>, RootedError> {
    let key_object = key_object_class(c)?;
    let secret = secret_key_class(c, key_object)?;
    let asymmetric = asymmetric_key_class(c, key_object)?;
    let mut classes = vec![
        (Class::KeyObject, key_object),
        (Class::SecretKeyObject, secret),
    ];
    for (class, name) in [
        (Class::PublicKeyObject, "PublicKeyObject"),
        (Class::PrivateKeyObject, "PrivateKeyObject"),
    ] {
        classes.push((class, leaf_key_class(c, asymmetric, name)?));
    }
    Ok(classes)
}

/// `KeyObject` itself: its constructor, `type` getter, `equals` and `from` members.
fn key_object_class(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let key_object = c.host_constructor_named(
        crate::host::shared_vm::operation!("cryptoKeyObjectConstructor"),
        "KeyObject",
    )?;
    let prototype = get(c, key_object, "prototype")?;
    define_getters(
        c,
        prototype,
        &[(
            "type",
            crate::host::shared_vm::marked_operation!("cryptoKeyObjectType"),
        )],
        Members::Declared,
    )?;
    define_methods(
        c,
        prototype,
        &[(
            "equals",
            crate::host::shared_vm::marked_operation!("cryptoKeyObjectEquals"),
        )],
        Members::Declared,
    )?;
    to_string_tag(c, prototype, "KeyObject")?;
    define_methods(
        c,
        key_object,
        &[(
            "from",
            crate::host::shared_vm::marked_operation!("cryptoKeyObjectFrom"),
        )],
        Members::Declared,
    )?;
    Ok(key_object)
}

/// `SecretKeyObject`: a KeyObject subclass with its size getter and its `export` methods.
fn secret_key_class(c: &mut Context<'_>, key_object: RootId) -> Result<RootId, RootedError> {
    let secret = subclass(
        c,
        crate::host::shared_vm::marked_operation!("cryptoKeyObjectConstructor"),
        "SecretKeyObject",
        key_object,
    )?;
    let prototype = get(c, secret, "prototype")?;
    define_getters(
        c,
        prototype,
        &[(
            "symmetricKeySize",
            crate::host::shared_vm::marked_operation!("cryptoKeyObjectSymmetricKeySize"),
        )],
        Members::Declared,
    )?;
    define_methods(
        c,
        prototype,
        &[
            (
                "export",
                crate::host::shared_vm::marked_operation!("cryptoKeyObjectExportSecret"),
            ),
            (
                "toCryptoKey",
                crate::host::shared_vm::marked_operation!("cryptoKeyObjectToCryptoKey"),
            ),
        ],
        Members::Declared,
    )?;
    Ok(secret)
}

/// `AsymmetricKeyObject`: the base of the public and private classes.
fn asymmetric_key_class(c: &mut Context<'_>, key_object: RootId) -> Result<RootId, RootedError> {
    let asymmetric = subclass(
        c,
        crate::host::shared_vm::marked_operation!("cryptoKeyObjectConstructor"),
        "AsymmetricKeyObject",
        key_object,
    )?;
    let prototype = get(c, asymmetric, "prototype")?;
    define_getters(
        c,
        prototype,
        &[
            (
                "asymmetricKeyType",
                crate::host::shared_vm::marked_operation!("cryptoKeyObjectAsymmetricKeyType"),
            ),
            (
                "asymmetricKeyDetails",
                crate::host::shared_vm::marked_operation!("cryptoKeyObjectAsymmetricKeyDetails"),
            ),
        ],
        Members::Declared,
    )?;
    define_methods(
        c,
        prototype,
        &[(
            "toCryptoKey",
            crate::host::shared_vm::marked_operation!("cryptoKeyObjectToCryptoKey"),
        )],
        Members::Declared,
    )?;
    Ok(asymmetric)
}

/// `PublicKeyObject` or `PrivateKeyObject`: a leaf class whose `export` writes the key out.
fn leaf_key_class(
    c: &mut Context<'_>,
    asymmetric: RootId,
    name: &str,
) -> Result<RootId, RootedError> {
    let constructor = subclass(
        c,
        crate::host::shared_vm::marked_operation!("cryptoKeyObjectConstructor"),
        name,
        asymmetric,
    )?;
    let prototype = get(c, constructor, "prototype")?;
    define_methods(
        c,
        prototype,
        &[(
            "export",
            crate::host::shared_vm::marked_operation!("cryptoKeyObjectExportAsymmetric"),
        )],
        Members::Declared,
    )?;
    Ok(constructor)
}

/// `internal/crypto/keys`: the key classes and the public creators, with the predicates.
pub(crate) fn internal_module(c: &mut Context<'_>) -> Outcome {
    let crypto = exports::module(c)?;
    let module = c.object_rooted()?;
    for name in ["createSecretKey", "createPublicKey", "createPrivateKey"] {
        let function = get(c, crypto, name)?;
        put(c, module, name, function)?;
    }
    for (name, class) in [
        ("KeyObject", Class::KeyObject),
        ("CryptoKey", Class::CryptoKey),
        ("SecretKeyObject", Class::SecretKeyObject),
        ("PublicKeyObject", Class::PublicKeyObject),
        ("PrivateKeyObject", Class::PrivateKeyObject),
    ] {
        let constructor = crate::modules::crypto_node::class(c, class)?;
        put(c, module, name, constructor)?;
    }
    for (name, operation) in [
        (
            "isKeyObject",
            crate::host::shared_vm::operation!("cryptoIsKeyObject"),
        ),
        (
            "isCryptoKey",
            crate::host::shared_vm::operation!("cryptoIsCryptoKey"),
        ),
    ] {
        let function = c.host_function_named(operation, name)?;
        put(c, module, name, function)?;
    }
    Ok(module)
}
