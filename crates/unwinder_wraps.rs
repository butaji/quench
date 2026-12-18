//! The link arguments of every binary and test that links `quench-node`. Its `__wrap_dl_iterate_phdr`
//! and `__wrap__dl_find_object` answer the unwinder's queries for the objects of the native addons
//! the CLI loads itself (`napi/addon_loader`), which no dynamic loader registers, and call the
//! C library's functions otherwise. Wrapping needs the symbol names at link time, on GNU/Linux only.

/// The C library entry points the unwinder queries, wrapped by quench-node.
const WRAPPED_SYMBOLS: &[&str] = &["dl_iterate_phdr", "_dl_find_object"];

/// Emits the wrap flags for the link arguments of `target`, a `cargo::rustc-link-arg-*` suffix such
/// as `bins`, `tests`, `examples` or `bin=quench`.
pub fn emit(target: &str) {
    let linux_gnu = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu");
    if !linux_gnu {
        return;
    }
    for symbol in WRAPPED_SYMBOLS {
        println!("cargo::rustc-link-arg-{target}=-Wl,--wrap={symbol}");
    }
}
