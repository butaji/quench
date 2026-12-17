//! Native provider facts consumed by the configured SDK normalization policy.
#[path = "crypto_provider_facts.rs"]
pub(crate) mod native;
use crate::host::shared_vm::marked_operation;
use crate::modules::event_target_shared_vm::{install_members, Attrs, Key, Member, MethodData};
use crate::modules::host_members::define_data;
use crate::modules::js::{get, Context, THIRD_ARGUMENT};
use crate::modules::node_errors_shared_vm::{ensure, throw_plain_coded, ErrorClass};
use quench_runtime::{BuiltinBrand, RootId, RootedError};
pub(crate) fn install(c: &mut Context<'_>, binding: RootId) -> Result<(), RootedError> {
    openssl::init();
    // The same constructor/constant values must be available at both SDK ABIs.
    let keys = super::crypto_key_shared_vm::binding(c)?;
    let mut entries = Vec::new();
    for key in c.own_keys_rooted(keys)? {
        let value = c.get_property_rooted(keys, key)?;
        entries.push((Key::Rooted(key), value));
    }
    define_data(c, binding, &entries, Attrs::ENUMERABLE)?;
    let names = [
        "secureBuffer",
        "secureHeapUsed",
        "randomFillSync",
        "getFipsCrypto",
        "getFipsCryptoGeneration",
        "setFipsCrypto",
        "testFipsCrypto",
        "getCiphers",
        "getHashes",
        "getCachedAliases",
        "getMacs",
        "timingSafeEqual",
        "isKeyAlgorithmAvailable",
        "getOpenSSLSecLevelCrypto",
    ];
    let mut members = Vec::with_capacity(names.len());
    let mut captures = Vec::with_capacity(names.len());
    for (slot, name) in names.into_iter().enumerate() {
        captures.push(c.string_rooted(name));
        members.push(Member::method(
            name,
            marked_operation!("cryptoProviderFacts"),
            MethodData::Capture(slot),
        ));
    }
    install_members(c, binding, &members, Attrs::ENUMERABLE, &captures)
}
pub(crate) fn operation(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let op = c.host_function_data()?;
    let op = c.to_string(op)?;
    match op.as_str() {
        "timingSafeEqual" => timing_safe_equal(c, args),
        "secureBuffer" => secure_buffer(c, args),
        "randomFillSync" => random_fill(c, args),
        "setFipsCrypto" => set_fips_crypto(c, args),
        "isKeyAlgorithmAvailable" => key_algorithm_available(c, args),
        _ => inventory_operation(c, &op),
    }
}

/// The inventories an `operation` name answers: the digests, the ciphers and the MACs.
fn inventory_operation(c: &mut Context<'_>, op: &str) -> Result<RootId, RootedError> {
    match op {
        "getHashes" => super::crypto_secret_job_shared_vm::digest_inventory(c, false),
        "getCachedAliases" => super::crypto_secret_job_shared_vm::digest_inventory(c, true),
        "getCiphers" => algorithm_inventory(c, native::Kind::Cipher),
        "getMacs" => algorithm_inventory(c, native::Kind::Mac),
        _ => fact_operation(c, op),
    }
}

/// The native facts an `operation` name reports: the FIPS state and the secure heap.
fn fact_operation(c: &mut Context<'_>, op: &str) -> Result<RootId, RootedError> {
    match op {
        "secureHeapUsed" => Ok(c.bigint_rooted(native::secure_heap_used() as i128)),
        "getFipsCryptoGeneration" => Ok(c.bigint_rooted(i128::from(native::fips_generation()))),
        "getOpenSSLSecLevelCrypto" => openssl_security_level(c),
        "getFipsCrypto" => Ok(flag_number(c, native::fips_enabled())),
        "testFipsCrypto" => Ok(flag_number(c, native::test_fips_provider())),
        _ => Err(RootedError::host("Unknown native crypto provider fact")),
    }
}

/// A boolean fact as the JavaScript number the binding reports: `1` or `0`.
fn flag_number(c: &mut Context<'_>, enabled: bool) -> RootId {
    c.number(if enabled { 1.0 } else { 0.0 })
}

/// `timingSafeEqual(buf1, buf2)`: compares two byte views without an early exit.
fn timing_safe_equal(c: &mut Context<'_>, args: &[RootId]) -> Result<RootId, RootedError> {
    let left = args.first().copied().unwrap_or_else(|| c.undefined());
    let right = args.get(1).copied().unwrap_or_else(|| c.undefined());
    let left = view_argument_bytes(c, left, "buf1")?;
    let right = view_argument_bytes(c, right, "buf2")?;
    if left.len() != right.len() {
        return Err(throw_plain_coded(
            c,
            ErrorClass::RangeError,
            crate::modules::codes::CRYPTO_TIMING_SAFE_EQUAL_LENGTH,
            "Input buffers must have the same byte length",
        ));
    }
    let mut difference = 0u8;
    for (left, right) in left.iter().zip(&right) {
        difference |= left ^ right;
    }
    Ok(c.boolean(difference == 0))
}

/// The bytes of a `timingSafeEqual` argument `name`, which must be an ArrayBufferView.
fn view_argument_bytes(
    c: &mut Context<'_>,
    value: RootId,
    name: &str,
) -> Result<Vec<u8>, RootedError> {
    ensure(
        c.has_builtin_brand_rooted(value, quench_runtime::BuiltinBrand::ArrayBufferView)?,
        || {
            throw_plain_coded(
                c,
                ErrorClass::TypeError,
                crate::modules::codes::INVALID_ARG_TYPE,
                &format!(
                "The \"{name}\" argument must be an instance of Buffer, TypedArray, or DataView"
            ),
            )
        },
    )?;
    c.view_bytes_rooted(value)
        .ok_or_else(|| RootedError::host("ArrayBufferView lost its byte storage"))
}

/// `secureBuffer(length)`: a zeroed Uint8Array, since secure heap backing is not adopted.
fn secure_buffer(c: &mut Context<'_>, args: &[RootId]) -> Result<RootId, RootedError> {
    if native::secure_heap_initialized() {
        return Err(throw_plain_coded(
            c,
            ErrorClass::Error,
            crate::modules::codes::OPERATION_FAILED,
            "Active OpenSSL secure heap requires native backing-store adoption",
        ));
    }
    let value = args.first().copied().unwrap_or_else(|| c.undefined());
    let length = c
        .rooted_value(value)
        .and_then(|v| v.as_number())
        .filter(|n| n.is_finite() && *n >= 0.0 && *n <= u32::MAX as f64 && n.fract() == 0.0)
        .ok_or_else(|| RootedError::host("Invalid native secure buffer length"))?
        as usize;
    // With secure heap disabled, ordinary VM-owned backing is the same
    // allowed allocation class as Node's sandbox copy; GC owns lifetime.
    c.uint8_array_rooted(&vec![0; length])
}

/// `setFipsCrypto(enable)`: switches the FIPS provider, throwing OpenSSL's error on failure.
fn set_fips_crypto(c: &mut Context<'_>, args: &[RootId]) -> Result<RootId, RootedError> {
    let arg = args.first().copied().unwrap_or_else(|| c.undefined());
    let enable = c.truthy_rooted(arg)?;
    ensure(native::set_fips(enable), || {
        super::crypto_error_shared_vm::decorated(c, openssl::error::ErrorStack::get())
    })?;
    Ok(c.undefined())
}

/// `isKeyAlgorithmAvailable(name)`: whether OpenSSL provides the named key algorithm.
fn key_algorithm_available(c: &mut Context<'_>, args: &[RootId]) -> Result<RootId, RootedError> {
    let arg = args.first().copied().unwrap_or_else(|| c.undefined());
    let Some(name) = c.string_text(arg)? else {
        return Err(RootedError::host("Key algorithm name must be a string"));
    };
    Ok(c.boolean(native::key_available(&name)))
}

/// `getOpenSSLSecLevelCrypto()`: the security level of a default TLS context.
fn openssl_security_level(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let builder = openssl::ssl::SslContextBuilder::new(openssl::ssl::SslMethod::tls())
        .map_err(|stack| super::crypto_error_shared_vm::decorated(c, stack))?;
    Ok(c.number(builder.build().security_level() as f64))
}

/// `getCiphers()` and `getMacs()`: the algorithm names of `kind` as a JS array.
fn algorithm_inventory(c: &mut Context<'_>, kind: native::Kind) -> Result<RootId, RootedError> {
    let names = algorithm_names(kind);
    let values = names
        .into_iter()
        .map(|name| c.string_rooted(&name))
        .collect::<Vec<_>>();
    c.array_rooted(&values)
}

/// The names of `kind`'s algorithms. Node's public MAC inventory is normalized to lowercase
/// and deduplicated even when OpenSSL advertises mixed-case aliases.
fn algorithm_names(kind: native::Kind) -> Vec<String> {
    let names = native::names(kind);
    if !matches!(kind, native::Kind::Mac) {
        return names;
    }
    names
        .into_iter()
        .filter(|name| !is_numeric_mac_alias(name))
        .map(|name| name.to_ascii_lowercase())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Whether a MAC name is a dotted run of digit groups (`first.part...`), which Node omits.
fn is_numeric_mac_alias(name: &str) -> bool {
    let mut parts = name.split('.');
    let first = parts.next().unwrap_or_default();
    let rest = parts.collect::<Vec<_>>();
    !rest.is_empty()
        && !first.is_empty()
        && first.bytes().all(|byte| byte.is_ascii_digit())
        && rest
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

/// SDK already converted BufferSource ranges to bytes. Use intrinsic slot getters
/// and one bulk typed-array write; never evaluate public .buffer/.byteOffset.
fn random_fill(c: &mut Context<'_>, args: &[RootId]) -> Result<RootId, RootedError> {
    let missing = c.undefined();
    let input = args.first().copied().unwrap_or(missing);
    let integer = |c: &mut Context<'_>, index: usize| -> Result<usize, RootedError> {
        let value = args.get(index).copied().unwrap_or(missing);
        let n = c.rooted_value(value).and_then(|v| v.as_number());
        match n {
            Some(n) if n >= 0.0 && n.is_finite() && n.fract() == 0.0 && n <= usize::MAX as f64 => {
                Ok(n as usize)
            }
            _ => Err(RootedError::host("Invalid native random fill byte range")),
        }
    };
    let offset = integer(c, 1)?;
    let size = integer(c, THIRD_ARGUMENT)?;
    let (destination, set) = random_destination(c, input, offset, size)?;
    let mut bytes = vec![0; size];
    openssl::rand::rand_bytes(&mut bytes)
        .map_err(|stack| super::crypto_error_shared_vm::decorated(c, stack))?;
    random_write(c, destination, set, &bytes)?;
    Ok(c.undefined())
}

/// One generation owner for actual FIPS transitions and every SDK digest cache.
pub(crate) fn fips_generation() -> u64 {
    native::fips_generation()
}

pub(crate) fn random_destination(
    c: &mut Context<'_>,
    input: RootId,
    offset: usize,
    size: usize,
) -> Result<(RootId, RootId), RootedError> {
    c.with_startup_intrinsics(|c| {
        let global = c.global_root()?;
        let constructor = get(c, global, "Uint8Array")?;
        let byte_proto = get(c, constructor, "prototype")?;
        let typed_proto = c.prototype_rooted(byte_proto)?;
        let setter = get(c, typed_proto, "set")?;
        let (backing, base, length) =
            if c.has_builtin_brand_rooted(input, BuiltinBrand::AnyArrayBuffer)? {
                array_buffer_window(c, global, input)?
            } else {
                view_window(c, global, typed_proto, input)?
            };
        if offset.checked_add(size).is_none_or(|end| end > length) {
            return Err(RootedError::host("Native random fill range exceeds buffer"));
        }
        let offset = c.number((base + offset) as f64);
        let length = c.number(size as f64);
        let destination =
            c.construct_rooted(constructor, constructor, &[backing, offset, length])?;
        Ok((destination, setter))
    })
}

/// The whole buffer is the window; a SharedArrayBuffer reads its own byteLength getter.
fn array_buffer_window(
    c: &mut Context<'_>,
    global: RootId,
    input: RootId,
) -> Result<(RootId, usize, usize), RootedError> {
    let array = get(c, global, "ArrayBuffer")?;
    let proto = get(c, array, "prototype")?;
    let proto = if c.has_builtin_brand_rooted(input, BuiltinBrand::SharedArrayBuffer)? {
        let ctor = get(c, global, "SharedArrayBuffer")?;
        get(c, ctor, "prototype")?
    } else {
        proto
    };
    let key = c.string_rooted("byteLength");
    let descriptor = c.own_property_descriptor_rooted(proto, key)?;
    let getter = get(c, descriptor, "get")?;
    let length = c.call_rooted(getter, input, &[])?;
    Ok((input, 0, c.to_number(length)? as usize))
}

/// A view's window is its buffer, byteOffset and byteLength, read through the view prototype.
fn view_window(
    c: &mut Context<'_>,
    global: RootId,
    typed_proto: RootId,
    input: RootId,
) -> Result<(RootId, usize, usize), RootedError> {
    let proto = if c.has_builtin_brand_rooted(input, BuiltinBrand::DataView)? {
        let ctor = get(c, global, "DataView")?;
        get(c, ctor, "prototype")?
    } else {
        typed_proto
    };
    let buffer = view_getter(c, proto, input, "buffer")?;
    let offset = view_getter(c, proto, input, "byteOffset")?;
    let length = view_getter(c, proto, input, "byteLength")?;
    Ok((
        buffer,
        c.to_number(offset)? as usize,
        c.to_number(length)? as usize,
    ))
}

/// Reads one of a view's getters from `proto`, called on `input`.
fn view_getter(
    c: &mut Context<'_>,
    proto: RootId,
    input: RootId,
    name: &str,
) -> Result<RootId, RootedError> {
    let key = c.string_rooted(name);
    let desc = c.own_property_descriptor_rooted(proto, key)?;
    let getter = get(c, desc, "get")?;
    c.call_rooted(getter, input, &[])
}

pub(crate) fn random_write(
    c: &mut Context<'_>,
    destination: RootId,
    set: RootId,
    bytes: &[u8],
) -> Result<(), RootedError> {
    let source = c.uint8_array_rooted(bytes)?;
    c.call_rooted(set, destination, &[source])?;
    Ok(())
}
