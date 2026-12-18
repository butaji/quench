//! The scope an addon's undefined references bind against, and the loader-owned C ABI shims
//! (`dlopen`, `dlsym`, `dladdr`, ...) that give addons the loader's view instead of the C
//! library's. Lookup order: shims, Node-API exports, the C library, then loaded objects.

use super::{
    c_library::c_library_symbol,
    dynamic::Definition,
    tls, unwind, Handle, Object,
};
use libc::{c_char, c_int, c_void, Dl_info};
use std::{cell::RefCell, ffi::{CStr, CString}, ptr::null_mut, sync::Arc};

thread_local! {
    /// The message of the last failed loader call, until `dlerror` returns it.
    static PENDING: RefCell<Option<CString>> = const { RefCell::new(None) };
    /// The message `dlerror` returned last; it stays valid until the next `dlerror` call.
    static REPORTED: RefCell<Option<CString>> = const { RefCell::new(None) };
}

/// Records `message` as the thread's pending `dlerror` message.
fn set_error(message: &str) {
    PENDING.with(|pending| *pending.borrow_mut() = CString::new(message).ok());
}

/// The address of the scope's symbol `name`, or `None` when no scope member defines it.
pub(super) fn global_lookup(name: &CStr, scope: &[Arc<Object>]) -> Option<Definition> {
    host_definition(name).or_else(|| scope.iter().find_map(|object| object.define(name.to_bytes())))
}

/// The host's definition of `name`: a loader shim, a Node-API export, or a C library symbol.
fn host_definition(name: &CStr) -> Option<Definition> {
    let text = name.to_str().ok()?;
    let address = shim_address(text)
        .or_else(|| crate::modules::napi::exported_address(text))
        .or_else(|| c_library_symbol(name))?;
    Some(Definition {
        address: address as usize,
        value: 0,
        module: 0,
        ifunc: false,
    })
}

/// The loader's shim for the C library function `name`, if it has one.
fn shim_address(name: &str) -> Option<*const ()> {
    let address = match name {
        "dlopen" => quench_addon_dlopen as *const (),
        "dlsym" => quench_addon_dlsym as *const (),
        "dlvsym" => quench_addon_dlvsym as *const (),
        "dlclose" => quench_addon_dlclose as *const (),
        "dlerror" => quench_addon_dlerror as *const (),
        "dladdr" => quench_addon_dladdr as *const (),
        "dladdr1" => quench_addon_dladdr1 as *const (),
        "dlinfo" => quench_addon_dlinfo as *const (),
        "dl_iterate_phdr" => quench_addon_dl_iterate_phdr as *const (),
        "_dl_find_object" => quench_addon_dl_find_object as *const (),
        "__tls_get_addr" => tls::quench_addon_tls_get_addr as *const (),
        _ => return None,
    };
    Some(address)
}

/// The C handle value of `handle`: the global scope is 1, an object is `(index + 1) << 4`.
pub(super) fn raw_handle(handle: Handle) -> *mut c_void {
    match handle {
        Handle::Global => GLOBAL_RAW as *mut c_void,
        Handle::Object(index) => ((index + 1) << HANDLE_SHIFT) as *mut c_void,
    }
}

/// The handle a C caller passed. `RTLD_DEFAULT` (0) and `RTLD_NEXT` (-1) search the whole scope.
fn handle_from_raw(raw: usize) -> Handle {
    match raw {
        0 | GLOBAL_RAW | usize::MAX => Handle::Global,
        _ => Handle::Object((raw >> HANDLE_SHIFT).wrapping_sub(1)),
    }
}

/// The handle value of the global scope.
const GLOBAL_RAW: usize = 1;
/// The shift that leaves room for the global handle and the reserved C handle values.
const HANDLE_SHIFT: u32 = 4;

/// `dlopen(path, flags)`: a null path is the global scope; failures set `dlerror`.
///
/// # Safety
/// `path`, when not null, must be a NUL-terminated string.
pub(super) unsafe extern "C" fn quench_addon_dlopen(path: *const c_char, flags: c_int) -> *mut c_void {
    if path.is_null() {
        return raw_handle(Handle::Global);
    }
    // SAFETY: a non-null dlopen path is a NUL-terminated string, per this function's contract.
    let path = unsafe { CStr::from_ptr(path) };
    match super::open(path, flags) {
        Ok(handle) => raw_handle(handle),
        Err(message) => {
            set_error(&message);
            null_mut()
        }
    }
}

/// `dlsym(handle, name)`: the address of `name` in the handle's scope.
///
/// # Safety
/// `name` must be a NUL-terminated string.
pub(super) unsafe extern "C" fn quench_addon_dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void {
    // SAFETY: dlsym names are NUL-terminated strings, per this function's contract.
    let name = unsafe { CStr::from_ptr(name) };
    match super::symbol(&handle_from_raw(handle as usize), name) {
        Some(address) => address,
        None => {
            set_error(&format!("undefined symbol: {}", name.to_string_lossy()));
            null_mut()
        }
    }
}

/// `dlvsym`: the version is not part of name resolution here, so it searches like `dlsym`.
///
/// # Safety
/// `name` must be a NUL-terminated string; the version is not read.
pub(super) unsafe extern "C" fn quench_addon_dlvsym(
    handle: *mut c_void,
    name: *const c_char,
    _version: *const c_char,
) -> *mut c_void {
    // SAFETY: forwarded with the same contract as `dlsym`.
    unsafe { quench_addon_dlsym(handle, name) }
}

/// `dlclose`: objects are never unloaded, so closing always succeeds.
pub(super) extern "C" fn quench_addon_dlclose(_handle: *mut c_void) -> c_int {
    0
}

/// `dlerror`: the last failure's message, reported once; null when there is none.
pub(super) extern "C" fn quench_addon_dlerror() -> *mut c_char {
    let message = PENDING.with(|pending| pending.borrow_mut().take());
    REPORTED.with(|reported| {
        *reported.borrow_mut() = message;
        reported
            .borrow()
            .as_ref()
            .map_or(null_mut(), |message| message.as_ptr().cast_mut())
    })
}

/// Fills `info` for an address inside `object`: its path, base, and nearest symbol.
///
/// # Safety
/// `info` must be writable; `dladdr` callers pass their `Dl_info`.
unsafe fn describe(object: &Object, address: usize, info: *mut Dl_info) {
    let offset = address.wrapping_sub(object.mapping.bias) as u64;
    let symbol = object.nearest_symbol(offset).map(|index| {
        let sym = object.sym(index);
        (object.name_of(&sym).as_ptr(), object.definition_at(index).address)
    });
    let (name, value) = symbol.map_or((std::ptr::null(), null_mut()), |(name, value)| {
        (name, value as *mut c_void)
    });
    // SAFETY: the caller's `Dl_info` is writable, per this function's contract.
    unsafe {
        *info = Dl_info {
            dli_fname: object.path.as_ptr(),
            dli_fbase: object.mapping.bias as *mut c_void,
            dli_sname: name,
            dli_saddr: value,
        }
    };
}

/// `dladdr(address, info)`: loader objects describe themselves; host addresses go to the C library.
///
/// # Safety
/// `info` must be a writable `Dl_info`.
pub(super) unsafe extern "C" fn quench_addon_dladdr(address: *const c_void, info: *mut Dl_info) -> c_int {
    let Some(object) = super::object_containing(address as usize) else {
        // SAFETY: a host address is described by the C library's own `dladdr`, with the same arguments.
        return unsafe { libc::dladdr(address, info) };
    };
    // SAFETY: forwarded with this function's contract on `info`.
    unsafe { describe(&object, address as usize, info) };
    1
}

/// `dladdr1`: the extra information is not provided; it answers like `dladdr`.
///
/// # Safety
/// `info` must be a writable `Dl_info`.
pub(super) unsafe extern "C" fn quench_addon_dladdr1(
    address: *const c_void,
    info: *mut Dl_info,
    _extra: *mut *mut c_void,
    _flags: c_int,
) -> c_int {
    // SAFETY: forwarded with the same contract as `dladdr`.
    unsafe { quench_addon_dladdr(address, info) }
}

/// `dlinfo`: no request is supported; it fails and sets `dlerror`.
pub(super) extern "C" fn quench_addon_dlinfo(_handle: *mut c_void, _request: c_int, _arg: *mut c_void) -> c_int {
    set_error("dlinfo: unsupported request");
    -1
}

/// `dl_iterate_phdr`: the C library's objects first, then the loader's.
///
/// # Safety
/// `callback` must be a valid callback when present, and `data` whatever it expects.
pub(super) unsafe extern "C" fn quench_addon_dl_iterate_phdr(
    callback: Option<unwind::PhdrCallback>,
    data: *mut c_void,
) -> c_int {
    let real = c_library_symbol(c"dl_iterate_phdr").map(|address| {
        // SAFETY: the C library's `dl_iterate_phdr` has this signature.
        unsafe { std::mem::transmute::<*const (), unwind::IteratePhdr>(address) }
    });
    // SAFETY: the callback and data are the caller's, per this function's contract.
    unsafe { unwind::iterate_phdr(real, callback, data) }
}

/// `_dl_find_object`: the loader's objects first, then the C library's.
///
/// # Safety
/// `result` must be a writable `dl_find_object` record.
pub(super) unsafe extern "C" fn quench_addon_dl_find_object(
    pc: *mut c_void,
    result: *mut unwind::DlFindObject,
) -> c_int {
    let real = c_library_symbol(c"_dl_find_object").map(|address| {
        // SAFETY: the C library's `_dl_find_object` has this signature.
        unsafe { std::mem::transmute::<*const (), unwind::FindObject>(address) }
    });
    // SAFETY: `result` is the caller's record, per this function's contract.
    unsafe { unwind::find_object(real, pc, result) }
}
