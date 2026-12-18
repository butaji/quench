//! The C library's symbols as the executable holds them: the scope an addon's references to
//! `libc.so.6`, `libm.so.6`, `libpthread.so.0`, `libdl.so.2`, `librt.so.1` and `libgcc_s.so.1`
//! bind to, so every addon runs on the process's one C library.
//!
//! A statically linked CLI registers the table its build script generates (`register_c_library`):
//! a static executable has no dynamic symbol table. Elsewhere the C library is a shared object the
//! program interpreter loaded, and its own lookup (`dlsym(RTLD_DEFAULT)`) is the scope.

use std::sync::OnceLock;

/// One C library symbol: its name without version and its address in this process.
pub struct CSymbol {
    pub name: &'static str,
    pub address: *const (),
}

// SAFETY: a symbol's address is a fixed location of the executable, shared read-only.
unsafe impl Sync for CSymbol {}

/// The registered table's accessor, whose table is sorted by name.
static C_LIBRARY: OnceLock<fn() -> &'static [CSymbol]> = OnceLock::new();

/// Registers the static executable's C library table through `table`, an accessor run only when
/// an addon binds. The start code then names only the accessor, never the table: the link lays
/// constant data out by the executed functions that reference it, and a table named from `main`
/// would sit among the start's hot constants, resident in every run, addon or not.
pub fn register_c_library(table: fn() -> &'static [CSymbol]) {
    let _ = C_LIBRARY.set(table);
}

/// The address of C library symbol `name`, if the process's C library defines it.
pub(super) fn c_library_symbol(name: &std::ffi::CStr) -> Option<*const ()> {
    match C_LIBRARY.get() {
        Some(table) => {
            let table = table();
            let text = name.to_str().ok()?;
            let index = table.binary_search_by(|symbol| symbol.name.cmp(text)).ok()?;
            Some(table[index].address)
        }
        None => {
            // SAFETY: a lookup in the global scope with a NUL-terminated name.
            let address = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
            (!address.is_null()).then_some(address.cast_const().cast())
        }
    }
}
