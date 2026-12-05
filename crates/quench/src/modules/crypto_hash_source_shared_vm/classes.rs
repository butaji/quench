//! The public classes and factories: their constructors, prototype methods and deprecation exports.
use super::super::{crypto_hash_shared_vm, util_module_shared_vm};
use super::*;
use crate::host::shared_vm::{MarkedOperation, marked_operation};

/// Where a prototype's method comes from: its own operation, or Hash's prototype.
#[derive(Clone, Copy)]
enum Method {
    Own(MarkedOperation),
    FromHash,
}

/// A public class: its constructor operation, its deprecation warning and its prototype's
/// methods in definition order.
struct Class {
    name: &'static str,
    operation: MarkedOperation,
    deprecation: (&'static str, &'static str),
    methods: &'static [(&'static str, Method)],
}

/// Hash first: Hmac's prototype shares methods of Hash's.
const CLASSES: [Class; 2] = [
    Class {
        name: HASH,
        operation: marked_operation!("cryptoPublicHash"),
        deprecation: ("crypto.Hash constructor is deprecated.", "DEP0179"),
        methods: &[
            (
                "copy",
                Method::Own(marked_operation!("cryptoPublicHashCopy")),
            ),
            (
                "_transform",
                Method::Own(marked_operation!("cryptoPublicHashTransform")),
            ),
            (
                "_flush",
                Method::Own(marked_operation!("cryptoPublicHashFlush")),
            ),
            (
                "update",
                Method::Own(marked_operation!("cryptoPublicHashUpdate")),
            ),
            (
                "digest",
                Method::Own(marked_operation!("cryptoPublicHashDigest")),
            ),
        ],
    },
    Class {
        name: HMAC,
        operation: marked_operation!("cryptoPublicHmac"),
        deprecation: ("crypto.Hmac constructor is deprecated.", "DEP0181"),
        methods: &[
            ("update", Method::FromHash),
            (
                "digest",
                Method::Own(marked_operation!("cryptoPublicHmacDigest")),
            ),
            (
                "_flush",
                Method::Own(marked_operation!("cryptoPublicHmacFlush")),
            ),
            ("_transform", Method::FromHash),
        ],
    },
];
const FACTORIES: [(&str, MarkedOperation); 2] = [
    ("createHash", marked_operation!("cryptoPublicCreateHash")),
    ("createHmac", marked_operation!("cryptoPublicCreateHmac")),
];
/// The policy data's private keys of an instance, with their symbols' descriptions.
const INSTANCE_KEYS: [(&str, &str); 3] = [
    (HANDLE, "kHandle"),
    (STATE, "kState"),
    (FINALIZED, "kFinalized"),
];

/// Builds this policy with the module's canonical LazyTransform constructor.
pub(crate) fn install(
    c: &mut Context<'_>,
    public: RootId,
    lazy: RootId,
) -> Result<(RootId, RootId), RootedError> {
    let data = policy_data(c, public, lazy)?;
    let one_shot = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("cryptoPublicOneShot"),
        "hash",
        data,
    )?;
    put(c, public, "hash", one_shot)?;
    let parent = (lazy, get(c, lazy, "prototype")?);
    let [hash, hmac] = &CLASSES;
    let hash_prototype = install_class(c, public, data, parent, hash)?;
    let hmac_prototype = install_class(c, public, data, parent, hmac)?;
    install_methods(c, data, hash_prototype, hash_prototype, hash.methods)?;
    install_methods(c, data, hmac_prototype, hash_prototype, hmac.methods)?;
    for (name, callback) in FACTORIES {
        let function = c.host_function_named_with_data(callback.id(), name, data)?;
        put(c, public, name, function)?;
    }
    Ok((get(c, data, HASH)?, get(c, data, HMAC)?))
}

/// The policy's shared function data: the native binding's classes and one-shot digest,
/// the instances' private keys and the LazyTransform constructor.
fn policy_data(c: &mut Context<'_>, public: RootId, lazy: RootId) -> Result<RootId, RootedError> {
    let data = c.null_object_rooted()?;
    let native = crypto_hash_shared_vm::binding(c, public, &[])?;
    for (name, export) in [
        (ONE_SHOT_DIGEST, ONE_SHOT_DIGEST),
        (NATIVE_HASH, HASH),
        (NATIVE_HMAC, HMAC),
    ] {
        let value = get(c, native, export)?;
        put(c, data, name, value)?;
    }
    for (name, description) in INSTANCE_KEYS {
        let symbol = c.symbol_rooted(Some(description));
        put(c, data, name, symbol)?;
    }
    put(c, data, LAZY_TRANSFORM, lazy)?;
    Ok(data)
}

/// A class's constructor, inheriting from LazyTransform and exported behind its deprecation
/// warning; returns its prototype.
fn install_class(
    c: &mut Context<'_>,
    public: RootId,
    data: RootId,
    (lazy, lazy_prototype): (RootId, RootId),
    class: &Class,
) -> Result<RootId, RootedError> {
    let operation = class.operation.id();
    let constructor = c.host_constructor_named_with_data(operation, class.name, data)?;
    let prototype = get(c, constructor, "prototype")?;
    c.set_prototype_rooted(constructor, lazy)?;
    c.set_prototype_rooted(prototype, lazy_prototype)?;
    put(c, data, class.name, constructor)?;
    let (message, code) = class.deprecation;
    let message = c.string_rooted(message);
    let code = c.string_rooted(code);
    let exported = util_module_shared_vm::deprecated_wrapper(c, constructor, message, code)?;
    put(c, public, class.name, exported)?;
    Ok(prototype)
}

fn install_methods(
    c: &mut Context<'_>,
    data: RootId,
    prototype: RootId,
    hash_prototype: RootId,
    methods: &[(&str, Method)],
) -> Result<(), RootedError> {
    for &(name, method) in methods {
        let function = match method {
            Method::Own(callback) => c.host_function_named_with_data(callback.id(), name, data)?,
            Method::FromHash => get(c, hash_prototype, name)?,
        };
        put(c, prototype, name, function)?;
    }
    Ok(())
}
