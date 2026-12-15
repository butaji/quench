//! Callable constructor presentation delegates TLS policy to Rust.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::modules::js::{SEVENTH_ARGUMENT, THIRD_ARGUMENT, get, is_nullish, node_state, set};
use quench_runtime::{NativeContext, RootId, RootedError};
pub(crate) fn install(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let shared = node_state(context);
    if let Some(api) = shared.borrow().modules.tls_contexts.api {
        return Ok(api);
    }
    let api = super::surface::context_facades(context)?;
    let native = get(context, api, "NativeSecureContext")?;
    let binding = crypto_binding(context, native)?;
    set(context, api, "binding", binding)?;
    let prototype = get(context, native, "prototype")?;
    install_context_methods(context, prototype)?;
    let api = context.retain(api)?;
    shared.borrow_mut().modules.tls_contexts.api = Some(api);
    Ok(api)
}
/// Gives a host function the `name` Node's function of that name reports.
fn name_function(
    context: &mut NativeContext<'_>,
    function: RootId,
    name: &str,
) -> Result<(), RootedError> {
    let key = context.string_rooted("name");
    let text = context.string_rooted(name);
    install_members(
        context,
        function,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::CONFIGURABLE,
        &[text],
    )?;
    Ok(())
}
/// The `crypto` internal binding: SecureContext and the native crypto operations.
fn crypto_binding(context: &mut NativeContext<'_>, native: RootId) -> Result<RootId, RootedError> {
    let binding = context.object_rooted()?;
    #[cfg(quench_openssl_provider)]
    super::super::crypto_provider_shared_vm::install(context, binding)?;
    let key = context.string_rooted("SecureContext");
    install_members(
        context,
        binding,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[native],
    )?;
    if super::super::crypto_engine_shared_vm::SUPPORTED {
        let function =
            context.host_function(crate::host::shared_vm::operation!("cryptoSetEngineBinding"))?;
        name_function(context, function, "setEngine")?;
        set(context, binding, "setEngine", function)?;
    }
    super::super::crypto_secret_job_shared_vm::install(context, binding)?;
    #[cfg(quench_openssl_provider)]
    {
        let hashes = super::super::crypto_hash_shared_vm::binding(context, binding, &[])?;
        for name in ["Hash", "Hmac", "oneShotDigest"] {
            let function = get(context, hashes, name)?;
            set(context, binding, name, function)?;
        }
        super::super::crypto_signature_shared_vm::install(context, binding)?;
        super::super::crypto_rsa_shared_vm::install(context, binding)?;
    }
    Ok(binding)
}
/// SecureContext's native methods, then its configuration methods the engine supports.
fn install_context_methods(
    context: &mut NativeContext<'_>,
    prototype: RootId,
) -> Result<(), RootedError> {
    let native = [
        (
            "init",
            crate::host::shared_vm::marked_operation!("tlsContextInit"),
        ),
        (
            "setOptions",
            crate::host::shared_vm::marked_operation!("tlsContextSetOptions"),
        ),
        (
            "getMinProto",
            crate::host::shared_vm::marked_operation!("tlsContextGetMinProto"),
        ),
        (
            "getMaxProto",
            crate::host::shared_vm::marked_operation!("tlsContextGetMaxProto"),
        ),
    ];
    for (name, operation) in native {
        let function = context.host_function(operation.id())?;
        install_context_method(context, prototype, name, function)?;
    }
    install_configured_methods(context, prototype)
}

/// The configuration methods the engine supports, each dispatching to the configure operation.
fn install_configured_methods(
    context: &mut NativeContext<'_>,
    prototype: RootId,
) -> Result<(), RootedError> {
    let engine_methods = ["setClientCertEngine", "setEngineKey"];
    let configured = super::configuration::METHODS.iter().filter(|name| {
        super::super::crypto_engine_shared_vm::SUPPORTED || !engine_methods.contains(*name)
    });
    for name in configured {
        let action = context.string_rooted(name);
        let function = context.host_function_with_data(
            crate::host::shared_vm::operation!("tlsContextConfigure"),
            action,
        )?;
        install_context_method(context, prototype, name, function)?;
    }
    Ok(())
}

/// Names `function` after `name` and defines it as a writable, configurable method on `prototype`.
fn install_context_method(
    context: &mut NativeContext<'_>,
    prototype: RootId,
    name: &str,
    function: RootId,
) -> Result<(), RootedError> {
    name_function(context, function, name)?;
    let key = context.string_rooted(name);
    install_members(
        context,
        prototype,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[function],
    )?;
    Ok(())
}
fn protocol_json(context: &mut NativeContext<'_>, value: RootId) -> Result<String, RootedError> {
    let value = context.stringify_json_rooted(value)?;
    if context
        .rooted_value(value)
        .is_some_and(|value| value.is_undefined())
    {
        Ok("undefined".into())
    } else {
        context.to_string(value)
    }
}
/// The TLS protocol version names Node accepts, with their OpenSSL numbers.
const PROTOCOL_VERSIONS: &[(&str, i32)] = &[
    ("TLSv1", openssl_sys::TLS1_VERSION),
    ("TLSv1.1", openssl_sys::TLS1_1_VERSION),
    ("TLSv1.2", openssl_sys::TLS1_2_VERSION),
    ("TLSv1.3", openssl_sys::TLS1_3_VERSION),
];

/// Node's module-level default for an omitted version bound.
fn default_version(
    context: &mut NativeContext<'_>,
    api: RootId,
    minimum: bool,
) -> Result<RootId, RootedError> {
    let module = get(context, api, "module")?;
    get(
        context,
        module,
        if minimum {
            "DEFAULT_MIN_VERSION"
        } else {
            "DEFAULT_MAX_VERSION"
        },
    )
}

fn version(
    context: &mut NativeContext<'_>,
    api: RootId,
    value: RootId,
    minimum: bool,
) -> Result<RootId, RootedError> {
    let value = if is_nullish(context, value) {
        default_version(context, api, minimum)?
    } else {
        value
    };
    let text = context.string_text(value)?;
    let Some(raw) = text.as_deref().and_then(|text| {
        PROTOCOL_VERSIONS
            .iter()
            .find(|(name, _)| *name == text)
            .map(|(_, raw)| *raw)
    }) else {
        let detail = protocol_json(context, value)?;
        let which = if minimum { "minimum" } else { "maximum" };
        let error = context.type_error_rooted(&format!(
            "{detail} is not a valid {which} TLS protocol version"
        ))?;
        crate::modules::node_errors_shared_vm::decorate_type_error(
            context,
            error,
            crate::modules::codes::TLS_INVALID_PROTOCOL_VERSION,
        )?;
        return Err(context.throw(error));
    };
    Ok(context.number(f64::from(raw)))
}
pub(crate) fn initialize(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let receiver = args.first().copied().unwrap_or_else(|| context.undefined());
    let existing = args.get(1).copied().unwrap_or_else(|| context.undefined());
    let values = (THIRD_ARGUMENT..SEVENTH_ARGUMENT)
        .map(|index| {
            args.get(index)
                .copied()
                .unwrap_or_else(|| context.undefined())
        })
        .collect::<Vec<_>>();
    let api = install(context)?;
    if !context.truthy_rooted(existing)? {
        let constructor = get(context, api, "SecureContext")?;
        return context.construct_rooted(constructor, constructor, &values);
    }
    let [protocol, options, minimum, maximum] = values.as_slice() else {
        unreachable!()
    };
    check_protocol_conflicts(context, *protocol, *minimum, *maximum)?;
    let minimum = version(context, api, *minimum, true)?;
    let maximum = version(context, api, *maximum, false)?;
    let constructor = get(context, api, "contextConstructor")?;
    let inner = context.construct_rooted(constructor, constructor, &[])?;
    set(context, receiver, "context", inner)?;
    let inner = get(context, receiver, "context")?;
    let init = get(context, inner, "init")?;
    context.call_rooted(init, inner, &[*protocol, minimum, maximum])?;
    if context.truthy_rooted(*options)? {
        validate_options(context, *options)?;
        let inner = get(context, receiver, "context")?;
        let setter = get(context, inner, "setOptions")?;
        context.call_rooted(setter, inner, &[*options])?;
    }
    Ok(context.undefined())
}
/// A version bound may not be given alongside a secureProtocol.
fn check_protocol_conflicts(
    context: &mut NativeContext<'_>,
    protocol: RootId,
    minimum: RootId,
    maximum: RootId,
) -> Result<(), RootedError> {
    if !context.truthy_rooted(protocol)? {
        return Ok(());
    }
    for value in [minimum, maximum] {
        if !is_nullish(context, value) {
            let version = protocol_json(context, value)?;
            let protocol = protocol_json(context, protocol)?;
            let error = context.type_error_rooted(&format!(
                "TLS protocol version {version} conflicts with secureProtocol {protocol}"
            ))?;
            super::super::node_errors_shared_vm::decorate_type_error(
                context,
                error,
                crate::modules::codes::TLS_PROTOCOL_VERSION_CONFLICT,
            )?;
            return Err(context.throw(error));
        }
    }
    Ok(())
}

fn validate_options(context: &mut NativeContext<'_>, value: RootId) -> Result<(), RootedError> {
    use crate::modules::util_shared_vm::MAX_SAFE_INTEGER;
    let Some(number) = context
        .rooted_value(value)
        .and_then(|value| value.as_number())
    else {
        return Err(super::super::util_shared_vm::argument_type_error(
            context,
            value,
            "secureOptions",
            "number",
        )?);
    };
    if !number.is_finite() || number.fract() != 0.0 || number.abs() > MAX_SAFE_INTEGER {
        let received = super::super::util_shared_vm::range_error_received(context, value)?;
        let rule = if !number.is_finite() || number.fract() != 0.0 {
            "an integer".to_owned()
        } else {
            format!(">= -{MAX_SAFE_INTEGER} && <= {MAX_SAFE_INTEGER}")
        };
        let message = format!(
            "The value of \"secureOptions\" is out of range. It must be {rule}. Received {received}"
        );
        return Err(crate::modules::util_shared_vm::out_of_range_message(context, &message, crate::modules::util_shared_vm::Decoration::Hidden));
    }
    Ok(())
}
pub(crate) fn create(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let mut options = args.first().copied().unwrap_or_else(|| context.undefined());
    if !context.truthy_rooted(options)? {
        options = context.null_object_rooted()?;
    }
    let honor = get(context, options, "honorCipherOrder")?;
    let minimum = get(context, options, "minVersion")?;
    let maximum = get(context, options, "maxVersion")?;
    let protocol = get(context, options, "secureProtocol")?;
    let mut bits = get(context, options, "secureOptions")?;
    if context.truthy_rooted(honor)? {
        let preference = context.number(openssl_sys::SSL_OP_CIPHER_SERVER_PREFERENCE as f64);
        bits = context.bitwise_or_rooted(bits, preference)?;
    }
    let api = install(context)?;
    let constructor = get(context, api, "SecureContext")?;
    let outer = context.construct_rooted(
        constructor,
        constructor,
        &[protocol, bits, minimum, maximum],
    )?;
    super::configuration::configure(context, outer, options)?;
    Ok(outer)
}

pub(crate) fn binding(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    let api = install(context)?;
    get(context, api, "binding")
}
