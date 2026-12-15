//! Process-level crypto surface: `crypto.webcrypto`, `crypto.getFips`, the engine and FIPS
//! setters, and the globals installed at startup.

use super::*;
use crate::modules::event_target_shared_vm::{
    Accessor, AccessorName, Attrs, Key, Member, MethodData, install_members,
};
use crate::modules::host_members::define_data;

pub(crate) fn webcrypto(c: &mut Context<'_>) -> Outcome {
    Ok(intrinsics(c)?.webcrypto)
}

/// `crypto.webcrypto` (and `globalThis.crypto`).
pub(crate) fn webcrypto_getter(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    webcrypto(c)
}

/// `crypto.subtle`.
pub(crate) fn subtle_getter(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let crypto = webcrypto(c)?;
    get(c, crypto, "subtle")
}

/// `crypto.getRandomValues`: a function that needs no `Crypto` receiver.
pub(crate) fn get_random_values_getter(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    c.host_function_named(
        crate::host::shared_vm::operation!("cryptoGetRandomValuesUnbound"),
        "getRandomValues",
    )
}

/// `crypto.secureHeapUsed()`: no secure heap is configured.
pub(crate) fn secure_heap_used(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let result = c.object_rooted()?;
    for name in ["total", "used", "utilization", "min"] {
        let zero = c.number(0.0);
        put(c, result, name, zero)?;
    }
    Ok(result)
}

/// `crypto.getFips()`.
pub(crate) fn get_fips(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let enabled = crate::modules::crypto_provider_facts::fips_enabled();
    Ok(c.number(f64::from(u8::from(enabled))))
}

/// `crypto.setFips(enabled)`.
pub(crate) fn set_fips(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let value = arg(c, args, 0);
    let enable = c.truthy_rooted(value)?;
    if enable && !crate::modules::crypto_provider_facts::set_fips(true) {
        return Err(errors::throw(
            c,
            CryptoError::FeatureUnavailable("OpenSSL FIPS mode"),
        ));
    }
    if !enable {
        crate::modules::crypto_provider_facts::set_fips(false);
    }
    Ok(c.undefined())
}

/// `crypto.setEngine(id[, flags])`: no engine is loadable under OpenSSL 3's providers.
pub(crate) fn set_engine(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let (id, flags) = (arg(c, args, 0), arg(c, args, 1));
    let id = string_argument(c, id, "id")?;
    if c.truthy_rooted(flags)?
        && c.rooted_value(flags)
            .and_then(|value| value.as_number())
            .is_none()
    {
        return Err(errors::invalid_type(c, flags, "flags", "of type number"));
    }
    Err(errors::throw(c, CryptoError::EngineUnknown(&id)))
}

/// Installs `globalThis.crypto` and the lazy WebCrypto class globals.
pub(crate) fn install_global(c: &mut Context<'_>) -> Result<(), RootedError> {
    let global = c.global_root()?;
    let exceptions = c.host_function(crate::host::shared_vm::operation!(
        "webDomExceptionInitialize"
    ))?;
    c.define_lazy_data_properties_rooted(global, &["DOMException"], false, exceptions)?;
    let initialize =
        c.host_function(crate::host::shared_vm::operation!("cryptoWebClassGlobals"))?;
    c.define_lazy_data_properties_rooted(
        global,
        &["Crypto", "SubtleCrypto", "CryptoKey"],
        false,
        initialize,
    )?;
    let crypto = Member::Accessor(Accessor {
        key: Key::Name("crypto"),
        getter: crate::host::shared_vm::marked_operation!("get crypto"),
        setter: None,
        getter_data: MethodData::Plain,
        setter_data: MethodData::Plain,
        naming: AccessorName::Keyed,
    });
    install_members(c, global, &[crypto], Attrs::ENUMERABLE, &[])
}

/// The lazy `Crypto`, `SubtleCrypto` and `CryptoKey` globals' initializer.
pub(crate) fn web_class_globals(c: &mut Context<'_>, _: RootId, _: &[RootId]) -> Outcome {
    let global = c.global_root()?;
    for (name, class_id) in [
        ("Crypto", Class::Crypto),
        ("SubtleCrypto", Class::SubtleCrypto),
        ("CryptoKey", Class::CryptoKey),
    ] {
        let constructor = class(c, class_id)?;
        let key = c.string_rooted(name);
        define_data(c, global, &[(Key::Rooted(key), constructor)], Attrs::HIDDEN)?;
    }
    Ok(c.undefined())
}
