// The same generator is the native build script entry point and a
// checked module of the library in metadata builds.
#[cfg(not(quench_metadata))]
#[path = "../quench-bjit/build.rs"]
mod generator;
#[cfg(not(quench_metadata))]
use generator::*;

#[cfg(quench_metadata)]
#[path = "../quench-bjit/build/columns.rs"]
mod columns;
#[cfg(quench_metadata)]
#[path = "../build_write.rs"]
mod build_write;
#[cfg(quench_metadata)]
#[path = "../build_mode.rs"]
mod build_mode;

#[cfg(quench_metadata)]
fn main() {
    const { assert!(build_mode::CHECK, "quench_metadata requires QUENCH_NO_STENCILS=check") }
    println!("cargo::rerun-if-changed=build.rs");
    build_mode::configure();
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    columns::write_empty_table(&out, &out.join("rustc_stencils.rs"));
}
