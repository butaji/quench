//! Loading native addons: `process.dlopen` opens the library, finds its registration entry
//! and runs it against the addon's `module.exports`.

use super::*;
use addon_loader::Handle;

/// The `module_api_version` an addon declares through `node_api_module_get_api_version_v1`.
fn declared_api_version(library: &Handle) -> i32 {
    let default = crate::modules::process_state::NODE_API_DEFAULT_MODULE_API_VERSION
        .parse()
        .unwrap_or(0);
    let Some(address) = addon_loader::symbol(library, c"node_api_module_get_api_version_v1") else {
        return default;
    };
    // SAFETY: the symbol is the documented `int32_t (*)(void)` version getter.
    let version: abi::ApiVersionFunction = unsafe { std::mem::transmute(address) };
    // SAFETY: the getter takes no arguments and is the addon's own code.
    unsafe { version() }
}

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
fn open_library(c: &mut Context<'_>, path: &CStr, flags: i32) -> Result<Handle, RootedError> {
    addon_loader::open(path, flags).map_err(|message| {
        errors::coded_error(c, crate::modules::codes::DLOPEN_FAILED, &message)
    })
}

/// The registration entry of a loaded addon: the module its constructors registered, or
/// its `napi_register_module_v1` symbol.
fn registration_entry(library: &Handle) -> Option<abi::RegisterFunction> {
    REGISTERED.with(Cell::take).or_else(|| {
        let address = addon_loader::symbol(library, c"napi_register_module_v1")?;
        // SAFETY: the symbol is the documented registration entry, with this signature.
        Some(unsafe { std::mem::transmute::<*mut c_void, abi::RegisterFunction>(address) })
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
    REGISTERED.with(|registered| registered.set(None));
    let library = open_library(c, &path, flags)?;
    let Some(register) = registration_entry(&library) else {
        return Err(unregistered_error(c, &filename));
    };
    let env = Env::new(c, &filename, declared_api_version(&library))?;
    let returned = enter(c, env, |env| {
        // SAFETY: entering registration with a live environment and exports handle.
        let exports = unsafe { &*env }.handle(exports);
        unsafe { register(env, exports) }
    })?;
    adopt_exports(c, module, exports_key, exports, returned)?;
    Ok(c.undefined())
}
