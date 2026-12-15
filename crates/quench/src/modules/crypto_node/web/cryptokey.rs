//! CryptoKey objects: the guest object over a key's native state, its `algorithm` and
//! `usages` projections, and the transport record that carries a key between realms.

use super::*;

const KEY_OBJECT_SLOT: &str = "\0crypto:cryptoKey.keyObject";
const ALGORITHM_SLOT: &str = "\0crypto:cryptoKey.algorithm";
const USAGES_SLOT: &str = "\0crypto:cryptoKey.usages";

pub(super) fn crypto_key_state(
    c: &mut Context<'_>,
    value: RootId,
) -> Result<Option<(Arc<Key>, KeyAlgorithm, bool, Vec<Usage>)>, RootedError> {
    let found = with_native(c, value, |native| match native {
        Native::CryptoKey(state) => Some((
            state.key.clone(),
            state.algorithm.clone(),
            state.extractable,
            state.usages.clone(),
        )),
        Native::Cipher(..)
        | Native::Signer(..)
        | Native::Key(..)
        | Native::Ecdh(..)
        | Native::DiffieHellman(..)
        | Native::Certificate(..) => None,
    })?;
    Ok(found.flatten())
}

/// `isCryptoKey(value)` (lib/internal/crypto/keys.js).
pub(crate) fn is_crypto_key(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let value = arg(c, args, 0);
    let found = crypto_key_state(c, value)?.is_some();
    Ok(c.boolean(found))
}

/// The KeyObject a CryptoKey holds (`KeyObject.from`), one per CryptoKey.
pub(crate) fn crypto_key_object(
    c: &mut Context<'_>,
    value: RootId,
) -> Result<Option<RootId>, RootedError> {
    let Some((key, ..)) = crypto_key_state(c, value)? else {
        return Ok(None);
    };
    if let Some(object) = private_slots::read(c, value, KEY_OBJECT_SLOT)? {
        return Ok(Some(object));
    }
    let object = keys::key_object(c, key)?;
    private_slots::write(c, value, KEY_OBJECT_SLOT, object)?;
    Ok(Some(object))
}

/// A same-realm clone of a CryptoKey.
pub(crate) fn clone_crypto_key(
    c: &mut Context<'_>,
    value: RootId,
) -> Result<Option<RootId>, RootedError> {
    match crypto_key_state(c, value)? {
        Some((key, algorithm, extractable, usages)) => {
            crypto_key(c, key, algorithm, extractable, usages).map(Some)
        }
        None => Ok(None),
    }
}

/// A CryptoKey's transport record, without its key material.
pub(crate) fn crypto_key_record(
    c: &mut Context<'_>,
    value: RootId,
) -> Result<Option<RootId>, RootedError> {
    let Some((_, algorithm, extractable, usages)) = crypto_key_state(c, value)? else {
        return Ok(None);
    };
    let record = c.null_object_rooted()?;
    put_algorithm_fields(c, record, &algorithm)?;
    let hash_first = c.boolean(algorithm.hash_first);
    put(c, record, "hashFirst", hash_first)?;
    let extractable = c.boolean(extractable);
    put(c, record, "extractable", extractable)?;
    let names: Vec<String> = usages.iter().map(|usage| usage.name().to_owned()).collect();
    let usages = string_array(c, &names)?;
    put(c, record, "usages", usages)?;
    Ok(Some(record))
}

/// The algorithm members of a transport record: `name`, `hash`, the lengths, the curve
/// and the public exponent, each only when the algorithm has it.
fn put_algorithm_fields(
    c: &mut Context<'_>,
    record: RootId,
    algorithm: &KeyAlgorithm,
) -> Result<(), RootedError> {
    let name = c.string_rooted(algorithm.algorithm.name());
    put(c, record, "name", name)?;
    if let Some(hash) = algorithm.hash {
        let hash = c.string_rooted(hash.name());
        put(c, record, "hash", hash)?;
    }
    for (field, number) in [
        ("length", algorithm.length),
        ("modulusLength", algorithm.modulus_length),
    ] {
        if let Some(number) = number {
            let number = c.number(f64::from(number));
            put(c, record, field, number)?;
        }
    }
    if let Some(curve) = algorithm.curve {
        let curve = c.string_rooted(curve);
        put(c, record, "namedCurve", curve)?;
    }
    if let Some(exponent) = &algorithm.public_exponent {
        let exponent = c.uint8_array_rooted(exponent)?;
        put(c, record, "publicExponent", exponent)?;
    }
    Ok(())
}

/// The CryptoKey a transport record describes, over the received key.
pub(crate) fn crypto_key_from_record(
    c: &mut Context<'_>,
    key: Arc<Key>,
    record: RootId,
) -> Outcome {
    let algorithm = key_algorithm_from_record(c, record)?;
    let extractable = get(c, record, "extractable")?;
    let extractable = c.truthy_rooted(extractable)?;
    let usages = usages_from_record(c, record)?;
    crypto_key(c, key, algorithm, extractable, usages)
}

/// The algorithm a transport record names, with its members.
fn key_algorithm_from_record(
    c: &mut Context<'_>,
    record: RootId,
) -> Result<KeyAlgorithm, RootedError> {
    let text = |c: &mut Context<'_>, name: &str| -> Result<Option<String>, RootedError> {
        let value = get(c, record, name)?;
        c.string_text(value)
    };
    let number = |c: &mut Context<'_>, name: &str| -> Result<Option<u32>, RootedError> {
        let value = get(c, record, name)?;
        Ok(c.rooted_value(value)
            .and_then(|value| value.as_number())
            .map(|number| number as u32))
    };
    let name = text(c, "name")?.unwrap_or_default();
    let algorithm_kind = Algorithm::by_name(&name)
        .ok_or_else(|| RootedError::host("unknown CryptoKey algorithm in transport record"))?;
    let mut algorithm = KeyAlgorithm::new(algorithm_kind);
    algorithm.hash = text(c, "hash")?.and_then(|hash| Hash::by_name(&hash));
    algorithm.length = number(c, "length")?;
    algorithm.modulus_length = number(c, "modulusLength")?;
    algorithm.curve = text(c, "namedCurve")?.and_then(|curve| {
        CURVES
            .iter()
            .find(|(web, _)| *web == curve)
            .map(|(web, _)| *web)
    });
    let exponent = get(c, record, "publicExponent")?;
    algorithm.public_exponent = buffer_bytes(c, exponent);
    let hash_first = get(c, record, "hashFirst")?;
    algorithm.hash_first = c.truthy_rooted(hash_first)?;
    Ok(algorithm)
}

/// The usages a transport record lists; names that are not usages are dropped.
fn usages_from_record(c: &mut Context<'_>, record: RootId) -> Result<Vec<Usage>, RootedError> {
    let usages_value = get(c, record, "usages")?;
    let mut usages = Vec::new();
    for item in c.array_like_values_rooted(usages_value)? {
        let item = c.to_string(item)?;
        if let Some(&(usage, _)) = USAGES.iter().find(|(_, known)| *known == item) {
            usages.push(usage);
        }
    }
    Ok(usages)
}

/// The guest projection of a key algorithm (`key.algorithm`).
fn algorithm_object(c: &mut Context<'_>, algorithm: &KeyAlgorithm) -> Outcome {
    let result = c.object_rooted()?;
    let name = c.string_rooted(algorithm.algorithm.name());
    put(c, result, "name", name)?;
    if let Some(modulus) = algorithm.modulus_length {
        let value = c.number(f64::from(modulus));
        put(c, result, "modulusLength", value)?;
    }
    if let Some(exponent) = &algorithm.public_exponent {
        let value = c.uint8_array_rooted(exponent)?;
        put(c, result, "publicExponent", value)?;
    }
    if algorithm.hash_first {
        if let Some(hash) = algorithm.hash {
            let value = hash_object(c, hash)?;
            put(c, result, "hash", value)?;
        }
    }
    if let Some(length) = algorithm.length {
        let value = c.number(f64::from(length));
        put(c, result, "length", value)?;
    }
    if !algorithm.hash_first {
        if let Some(hash) = algorithm.hash {
            let value = hash_object(c, hash)?;
            put(c, result, "hash", value)?;
        }
    }
    if let Some(curve) = algorithm.curve {
        let value = c.string_rooted(curve);
        put(c, result, "namedCurve", value)?;
    }
    Ok(result)
}

/// A guest `{ name }` object for a digest.
fn hash_object(c: &mut Context<'_>, hash: Hash) -> Outcome {
    let object = c.object_rooted()?;
    let name = c.string_rooted(hash.name());
    put(c, object, "name", name)?;
    Ok(object)
}

/// A new CryptoKey over `key`; a secret or private key must have a usage.
pub(super) fn crypto_key(
    c: &mut Context<'_>,
    key: Arc<Key>,
    algorithm: KeyAlgorithm,
    extractable: bool,
    usages: Vec<Usage>,
) -> Outcome {
    if usages.is_empty() && key.type_name() != "public" {
        return Err(errors::dom(
            c,
            "Usages cannot be empty when creating a key.",
            "SyntaxError",
        ));
    }
    let constructor = class(c, Class::CryptoKey)?;
    let prototype = get(c, constructor, "prototype")?;
    let object = c.object_rooted()?;
    c.set_prototype_rooted(object, prototype)?;
    let algorithm_value = algorithm_object(c, &algorithm)?;
    private_slots::write(c, object, ALGORITHM_SLOT, algorithm_value)?;
    let names: Vec<String> = usages.iter().map(|usage| usage.name().to_owned()).collect();
    let usages_value = string_array(c, &names)?;
    private_slots::write(c, object, USAGES_SLOT, usages_value)?;
    attach(
        c,
        object,
        Native::CryptoKey(Box::new(CryptoKeyState {
            key,
            algorithm,
            extractable,
            usages,
        })),
    )?;
    Ok(object)
}

fn this_crypto_key(
    c: &mut Context<'_>,
    this: RootId,
) -> Result<(Arc<Key>, KeyAlgorithm, bool, Vec<Usage>), RootedError> {
    match crypto_key_state(c, this)? {
        Some(state) => Ok(state),
        None => Err(errors::throw(c, CryptoError::InvalidThis("CryptoKey"))),
    }
}

/// `cryptoKey.type`.
pub(crate) fn key_type(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let (key, ..) = this_crypto_key(c, this)?;
    Ok(c.string_rooted(key.type_name()))
}

/// `cryptoKey.extractable`.
pub(crate) fn key_extractable(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    let (_, _, extractable, _) = this_crypto_key(c, this)?;
    Ok(c.boolean(extractable))
}

/// `cryptoKey.algorithm`.
pub(crate) fn key_algorithm(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    this_crypto_key(c, this)?;
    Ok(private_slots::read(c, this, ALGORITHM_SLOT)?.unwrap_or_else(|| c.undefined()))
}

/// `cryptoKey.usages`.
pub(crate) fn key_usages(c: &mut Context<'_>, this: RootId, _: &[RootId]) -> Outcome {
    this_crypto_key(c, this)?;
    Ok(private_slots::read(c, this, USAGES_SLOT)?.unwrap_or_else(|| c.undefined()))
}

/// `cryptoKey[util.inspect.custom](depth, options)`: the key's four members.
pub(crate) fn key_inspect(c: &mut Context<'_>, this: RootId, args: &[RootId]) -> Outcome {
    let (depth, options) = (arg(c, args, 0), arg(c, args, 1));
    if c.to_number(depth)? < 0.0 {
        return Ok(this);
    }
    let members = c.object_rooted()?;
    for (name, getter) in [
        (
            "type",
            key_type as fn(&mut Context<'_>, RootId, &[RootId]) -> Outcome,
        ),
        ("extractable", key_extractable),
        ("algorithm", key_algorithm),
        ("usages", key_usages),
    ] {
        let value = getter(c, this, &[])?;
        put(c, members, name, value)?;
    }
    let global = c.global_root()?;
    let object = get(c, global, "Object")?;
    let copy = c.object_rooted()?;
    let copy = call_method(c, object, "assign", &[copy, options])?;
    let option_depth = get(c, copy, "depth")?;
    let nested = if is_nullish(c, option_depth) {
        c.null()
    } else {
        let depth = c.to_number(option_depth)?;
        c.number(depth - 1.0)
    };
    put(c, copy, "depth", nested)?;
    let inspect = crate::modules::util_shared_vm::internal_inspect(c)?;
    let undefined = c.undefined();
    let text = c.call_rooted(inspect, undefined, &[members, copy])?;
    let text = c.to_string(text)?;
    Ok(c.string_rooted(&format!("CryptoKey {text}")))
}

/// The constructors WebIDL forbids calling.
pub(crate) fn illegal_constructor(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    Err(errors::throw(c, CryptoError::IllegalConstructor))
}
