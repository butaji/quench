//! `util.types`: the native brand predicates and the crypto key-class checks.

use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};

/// `util.types`, in Node's key order.
pub(crate) const TYPES: &[(&str, BuiltinBrand)] = &[
    ("isArgumentsObject", BuiltinBrand::ArgumentsObject),
    ("isArrayBuffer", BuiltinBrand::ArrayBuffer),
    ("isAsyncFunction", BuiltinBrand::AsyncFunction),
    ("isBigIntObject", BuiltinBrand::BigIntObject),
    ("isBooleanObject", BuiltinBrand::BooleanObject),
    ("isDataView", BuiltinBrand::DataView),
    ("isDate", BuiltinBrand::Date),
    ("isExternal", BuiltinBrand::External),
    ("isGeneratorFunction", BuiltinBrand::GeneratorFunction),
    ("isGeneratorObject", BuiltinBrand::GeneratorObject),
    ("isMap", BuiltinBrand::Map),
    ("isMapIterator", BuiltinBrand::MapIterator),
    (
        "isModuleNamespaceObject",
        BuiltinBrand::ModuleNamespaceObject,
    ),
    ("isNativeError", BuiltinBrand::NativeError),
    ("isNumberObject", BuiltinBrand::NumberObject),
    ("isPromise", BuiltinBrand::Promise),
    ("isProxy", BuiltinBrand::Proxy),
    ("isRegExp", BuiltinBrand::RegExp),
    ("isSet", BuiltinBrand::Set),
    ("isSetIterator", BuiltinBrand::SetIterator),
    ("isSharedArrayBuffer", BuiltinBrand::SharedArrayBuffer),
    ("isStringObject", BuiltinBrand::StringObject),
    ("isSymbolObject", BuiltinBrand::SymbolObject),
    ("isWeakMap", BuiltinBrand::WeakMap),
    ("isWeakSet", BuiltinBrand::WeakSet),
    ("isAnyArrayBuffer", BuiltinBrand::AnyArrayBuffer),
    ("isBoxedPrimitive", BuiltinBrand::BoxedPrimitive),
    ("isArrayBufferView", BuiltinBrand::ArrayBufferView),
    ("isTypedArray", BuiltinBrand::TypedArray),
    ("isUint8Array", BuiltinBrand::Uint8Array),
    ("isUint8ClampedArray", BuiltinBrand::Uint8ClampedArray),
    ("isUint16Array", BuiltinBrand::Uint16Array),
    ("isUint32Array", BuiltinBrand::Uint32Array),
    ("isInt8Array", BuiltinBrand::Int8Array),
    ("isInt16Array", BuiltinBrand::Int16Array),
    ("isInt32Array", BuiltinBrand::Int32Array),
    ("isFloat16Array", BuiltinBrand::Float16Array),
    ("isFloat32Array", BuiltinBrand::Float32Array),
    ("isFloat64Array", BuiltinBrand::Float64Array),
    ("isBigInt64Array", BuiltinBrand::BigInt64Array),
    ("isBigUint64Array", BuiltinBrand::BigUint64Array),
];

/// `util.types` predicates that test the crypto key classes by identity.
const KEY_TYPES: &[(&str, &str)] = &[("isKeyObject", "KeyObject"), ("isCryptoKey", "CryptoKey")];

/// `util.types`.
pub(crate) fn types_object(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let types = c.object_rooted()?;
    for (index, &(name, _)) in TYPES.iter().enumerate() {
        let data = c.number(index as f64);
        let predicate = function_with(
            c,
            crate::host::shared_vm::operation!("utilTypeCheck"),
            name,
            data,
        )?;
        let install_key = c.string_rooted(name);
        install_members(
            c,
            types,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[predicate],
        )?;
    }
    for &(name, class) in KEY_TYPES {
        let data = c.string_rooted(class);
        let predicate = function_with(
            c,
            crate::host::shared_vm::operation!("utilKeyTypeCheck"),
            name,
            data,
        )?;
        let install_key = c.string_rooted(name);
        install_members(
            c,
            types,
            &[Member::Data(
                Key::Rooted(install_key),
                DataValue::Capture(0),
            )],
            Attrs::ENUMERABLE,
            &[predicate],
        )?;
    }
    Ok(types)
}

pub(crate) fn types_check(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let index = c.to_number(data)? as usize;
    let value = arg(c, args, 0);
    let matches = c.has_builtin_brand_rooted(value, TYPES[index].1)?;
    Ok(c.boolean(matches))
}

pub(crate) fn key_type_check(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let class = c.to_string(data)?;
    let value = arg(c, args, 0);
    let matches = is_key_class(c, value, &class)?;
    Ok(c.boolean(matches))
}

/// Whether `value` is an instance of the crypto key class `class` (`KeyObject` or `CryptoKey`).
pub(crate) fn is_key_class(
    c: &mut Context<'_>,
    value: RootId,
    class: &str,
) -> Result<bool, RootedError> {
    if !c.is_object_rooted(value)? {
        return Ok(false);
    }
    // A value is no key of a crypto module not yet built.
    #[cfg(quench_openssl_provider)]
    let constructor = {
        use crate::modules::crypto_node::{built_class, Class};
        built_class(
            c,
            if class == "KeyObject" {
                Class::KeyObject
            } else {
                Class::CryptoKey
            },
        )
    };
    #[cfg(not(quench_openssl_provider))]
    let constructor: Option<RootId> = None;
    let Some(constructor) = constructor else {
        return Ok(false);
    };
    if !c.is_callable_rooted(constructor)? {
        return Ok(false);
    }
    c.instance_of_rooted(value, constructor)
}
