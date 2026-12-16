//! Accessors of the builtin modules' builders, and the native namespaces that are not public modules.

use super::*;
use crate::host::shared_vm::operation;

pub(crate) fn perf_hooks_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "perf_hooks")
}
pub(crate) fn module_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "module")
}

pub(crate) fn zlib_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "zlib")
}

/// `zlib`, found by name (`cached_builtin`): a compression stream builds it, which an image
/// keeps where its program can name one (`aot::cli`), so building every web stream class marks
/// no compressor.
pub(crate) fn zlib_module_named(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    cached_builtin(context, BuiltinModule::Zlib)
}

pub(crate) fn stream_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "stream")
}

/// `internalBinding/http2`'s binding, built by the module.
pub(crate) fn http2_binding(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::modules::http2_shared_vm::binding(context)
}

pub(crate) fn cares_binding(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "internalBinding/cares_wrap")
}

pub(crate) fn fs_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "fs")
}

pub(crate) fn buffer_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "buffer")
}

pub(crate) fn readline_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "readline")
}

pub(crate) fn util_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "util")
}

pub(crate) fn timers_promises_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "timers/promises")
}

pub(crate) fn crypto_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "crypto")
}

pub(crate) fn http_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "http")
}

pub(crate) fn https_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "https")
}

pub(crate) fn http2_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "http2")
}

pub(crate) fn tls_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "tls")
}

pub(crate) fn net_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "net")
}

pub(crate) fn vm_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "vm")
}

pub(crate) fn console_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "console")
}

pub(crate) fn child_process_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "child_process")
}

pub(crate) fn dns_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "dns")
}

pub(crate) fn events_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "events")
}

pub(crate) fn path_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    crate::modules::path_shared_vm::module(context)
}

pub(crate) fn url_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    builtin!(context, "url")
}
/// Private namespaces project the same original objects as the public globals.
/// `constants` (lib/constants.js): os's dlopen, errno, priority and signal constants, fs's
/// and crypto's, as one frozen object.
pub(super) fn constants_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    let os = builtin!(context, "os")?;
    let os = get(context, os, "constants")?;
    let mut sources = Vec::new();
    for group in ["dlopen", "errno", "priority", "signals"] {
        sources.push(get(context, os, group)?);
    }
    let fs = builtin!(context, "fs")?;
    sources.push(get(context, fs, "constants")?);
    #[cfg(quench_openssl_provider)]
    {
        let crypto = builtin!(context, "crypto")?;
        sources.push(get(context, crypto, "constants")?);
    }
    let module = context.object_rooted()?;
    for source in sources {
        for key in context.enumerable_own_keys_rooted(source, false, true)? {
            let value = context.get_property_rooted(source, key)?;
            context.define_data_property_rooted(module, key, value, false, true, false)?;
        }
    }
    context.prevent_extensions_rooted(module)?;
    Ok(module)
}

pub(super) fn native_global_namespace(
    context: &mut Context<'_>,
    names: &[&str],
) -> Result<RootId, RootedError> {
    context.with_startup_intrinsics(|context| {
        let global = context.global_root()?;
        let module = context.object_rooted()?;
        for name in names {
            let value = match context.startup_data_property_rooted(global, name) {
                Some(original) => original,
                None => get(context, global, name)?,
            };
            let key = context.string_rooted(name);
            context.define_data_property_rooted(module, key, value, true, true, true)?;
        }
        Ok(module)
    })
}

pub(super) fn task_queues_module(context: &mut Context<'_>) -> Result<RootId, RootedError> {
    let global = context.global_root()?;
    let raw_queue_key = context.string_rooted("\0quench:queueMicrotaskRaw");
    let raw_enqueue = context.get_property_rooted(global, raw_queue_key)?;
    let require = get(context, global, BOOTSTRAP_REQUIRE)?;
    let state = context.null_object_rooted()?;
    set(context, state, "enqueue", raw_enqueue)?;
    set(context, state, "require", require)?;
    let queue = context.host_function_named_with_data(
        operation!("taskQueueMicrotask"),
        "queueMicrotask",
        state,
    )?;
    let module = context.object_rooted()?;
    set(context, module, "queueMicrotask", queue)?;
    Ok(module)
}
