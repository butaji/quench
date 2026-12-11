//! Loading native addons: `process.dlopen` opens the library, finds its registration entry
//! and runs it against the addon's `module.exports`.

use super::*;

/// The `module_api_version` an addon declares through `node_api_module_get_api_version_v1`.
fn declared_api_version(library: *mut c_void) -> i32 {
    let symbol = c"node_api_module_get_api_version_v1";
    // SAFETY: dlsym on a live handle with a NUL-terminated name.
    let address = unsafe { libc::dlsym(library, symbol.as_ptr()) };
    let default = crate::modules::process_state::NODE_API_DEFAULT_MODULE_API_VERSION
        .parse()
        .unwrap_or(0);
    if address.is_null() {
        return default;
    }
    // SAFETY: the symbol is the documented `int32_t (*)(void)` version getter.
    let version: abi::ApiVersionFunction = unsafe { std::mem::transmute(address) };
    unsafe { version() }
}

/// Whether this binary links the C runtime statically (the qualification builds).
/// An addon links the shared C runtime, and `dlopen` would load a second
/// copy beside the static one, with its own thread-local storage and heap: addon code running
/// on a thread the static runtime created reads another runtime's thread state and faults
/// (the vitest scenario's rolldown binding, 2026-10-24).
const STATIC_C_RUNTIME: bool = cfg!(target_feature = "crt-static");

/// The position of `flags` in `process.dlopen(module, filename, flags)`.
const FLAGS_ARGUMENT: usize = 2;

/// The `flags` argument of `process.dlopen`, `RTLD_LAZY` when it is undefined.
fn dlopen_flags(c: &mut Context<'_>, args: &[RootId]) -> Result<i32, RootedError> {
    Ok(match args.get(FLAGS_ARGUMENT) {
        Some(&flags)
            if c.value_type_rooted(flags) != Some(quench_runtime::ValueType::Undefined) =>
        {
            c.to_number(flags)? as i32
        }
        _ => libc::RTLD_LAZY,
    })
}

/// Load the library at `path` with `flags`; a loader failure raises its message.
fn open_library(c: &mut Context<'_>, path: &CStr, flags: i32) -> Result<*mut c_void, RootedError> {
    // SAFETY: loading a native library runs its constructors, which is the purpose of dlopen.
    let library = unsafe { libc::dlopen(path.as_ptr(), flags) };
    if !library.is_null() {
        return Ok(library);
    }
    // SAFETY: dlerror returns the thread's last loader message or null.
    let message = unsafe { libc::dlerror() };
    let message = if message.is_null() {
        String::from("dlopen failed")
    } else {
        unsafe { CStr::from_ptr(message) }
            .to_string_lossy()
            .into_owned()
    };
    Err(errors::coded_error(
        c,
        crate::modules::codes::DLOPEN_FAILED,
        &message,
    ))
}

/// The registration entry of a loaded addon: the module its constructors registered, or
/// its `napi_register_module_v1` symbol.
fn registration_entry(library: *mut c_void) -> Option<abi::RegisterFunction> {
    REGISTERED.with(Cell::take).or_else(|| {
        // SAFETY: dlsym on the live handle; the symbol is the documented registration entry.
        let address = unsafe { libc::dlsym(library, c"napi_register_module_v1".as_ptr()) };
        (!address.is_null())
            .then(|| unsafe { std::mem::transmute::<*mut c_void, abi::RegisterFunction>(address) })
    })
}

/// Replace `module.exports` with the value registration returned, unless it is undefined
/// or the exports object itself.
fn adopt_exports(
    c: &mut Context<'_>,
    module: RootId,
    exports_key: RootId,
    exports: RootId,
    returned: RootId,
) -> Result<(), RootedError> {
    let undefined = c.value_type_rooted(returned) == Some(quench_runtime::ValueType::Undefined);
    if !undefined && !c.strict_equal_rooted(returned, exports)? {
        c.set_property_rooted(module, exports_key, returned, module)?;
    }
    Ok(())
}

/// The error `process.dlopen` raises when this build links the C runtime statically.
fn static_runtime_error(c: &mut Context<'_>, filename: &str) -> RootedError {
    let message = format!(
        "{filename}: native addons need a dynamically linked quench; this build links \
         the C runtime statically, and the addon's libc would run beside it"
    );
    errors::coded_error(c, crate::modules::codes::DLOPEN_FAILED, &message)
}

/// The error for an addon whose constructors registered no module and which exports no
/// registration entry.
fn unregistered_error(c: &mut Context<'_>, filename: &str) -> RootedError {
    let message = format!("Module did not self-register: '{filename}'.");
    errors::coded_error(c, crate::modules::codes::DLOPEN_FAILED, &message)
}

/// `process.dlopen(module, filename[, flags])`: load an addon and run its registration with
/// `module.exports`, replacing the exports when registration returns another value.
pub(crate) fn dlopen(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    for symbol in EXPORTS.iter().flat_map(|symbols| symbols.iter()) {
        std::hint::black_box(symbol.address);
    }
    let module = args.first().copied().unwrap_or_else(|| c.undefined());
    let filename = match args.get(1) {
        Some(&name) => c.to_string(name)?,
        None => String::new(),
    };
    let flags = dlopen_flags(c, args)?;
    let exports_key = c.string_rooted("exports");
    let exports = c.get_property_rooted(module, exports_key)?;
    let path =
        CString::new(filename.as_str()).map_err(|_| RootedError::host("invalid addon path"))?;
    if STATIC_C_RUNTIME {
        return Err(static_runtime_error(c, &filename));
    }
    REGISTERED.with(|registered| registered.set(None));
    let library = open_library(c, &path, flags)?;
    let Some(register) = registration_entry(library) else {
        return Err(unregistered_error(c, &filename));
    };
    let env = Env::new(c, &filename, declared_api_version(library))?;
    let returned = enter(c, env, |env| {
        // SAFETY: entering registration with a live environment and exports handle.
        let exports = unsafe { &*env }.handle(exports);
        unsafe { register(env, exports) }
    })?;
    adopt_exports(c, module, exports_key, exports, returned)?;
    Ok(c.undefined())
}
