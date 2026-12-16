//! Only the supernode catalog feeds the runtime. Keep stencil compilation,
//! object readers and their dependencies out of this build script.
#[path = "../../build_write.rs"]
mod build_write;
mod catalog;
#[allow(dead_code, unused_macros)]
#[path = "../../quench-stack/src/projection.rs"]
mod projection;
use catalog::supernodes;
use std::{env, path::Path};

/// Environment variable of the library (`stencils/supernodes.rs`) naming the generated list: `build/supernodes.rs`
/// writes `FAMILIES` and `SUPERNODES` from `supernodes.txt` to `OUT_DIR/supernodes.rs`.
const SUPERNODES_VAR: &str = "QUENCH_SUPERNODES";

fn main() {
    catalog::declare_cfg();
    println!("cargo::rerun-if-changed={}", supernodes::LIST);
    let (_, text) = supernodes::load(Path::new(env!("CARGO_MANIFEST_DIR")));
    let out = env::var_os("OUT_DIR").unwrap();
    let generated = Path::new(&out).join("supernodes.rs");
    build_write::write_if_changed(&generated, text).unwrap();
    println!("cargo::rustc-env={SUPERNODES_VAR}={}", generated.display());
}
