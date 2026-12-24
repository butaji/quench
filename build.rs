//! Links the functions a run executes first (src/quench.order): lld places the listed symbols in its order, so a run touches a dense
//! prefix of the seed's text. A symbol the list misses is placed after the rest: a stale list costs pages, not correctness.
fn main() {
    println!("cargo:rerun-if-changed=src/quench.order");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
        let order = format!("{}/src/quench.order", std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
        let open = std::env::var_os("CARGO_FEATURE_OPEN").is_some();
        let bin = if open { "quench-open" } else { "quench" };
        println!("cargo:rustc-link-arg-bin={bin}=-Wl,--symbol-ordering-file={order}");
        println!("cargo:rustc-link-arg-bin={bin}=-Wl,--no-warn-symbol-ordering");
        // What follows stands in for parts of a static C library; `node` is linked to the system's.
        if open || !std::env::var("CARGO_CFG_TARGET_FEATURE").is_ok_and(|f| f.split(',').any(|x| x == "crt-static")) { return }
        // The C library reads its tuning settings from the environment at every start, 134,000 of an empty program's 216,000 instructions. Its empty start hook stands in.
        println!("cargo:rustc-link-arg-bin=quench=-Wl,--wrap=__tunables_init,--defsym=__wrap___tunables_init=_dl_relocate_static_pie");
        if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64") { println!("cargo:rustc-link-arg-bin=quench=-Wl,--wrap=__libc_start_main") }
    }
}
