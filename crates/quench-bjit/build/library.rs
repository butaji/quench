//! Only the supernode catalog feeds the runtime. Keep stencil compilation,
//! object readers and their dependencies out of this build script.
mod catalog;
#[allow(dead_code, unused_macros)]
#[path = "../../quench-stack/src/projection.rs"]
mod projection;
use catalog::supernodes;
use std::{env, fs, path::Path};

/// Environment variable of the library (`stencils/supernodes.rs`) naming the generated list: `build/supernodes.rs`
/// writes `FAMILIES` and `SUPERNODES` from `supernodes.txt` to `OUT_DIR/supernodes.rs`.
const SUPERNODES_VAR: &str = "QUENCH_SUPERNODES";

fn main() {
    catalog::declare_cfg();
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    println!("cargo::rerun-if-changed={}", supernodes::OPCODE_TABLE);
    let (_, text) = supernodes::load(manifest);
    let out = env::var_os("OUT_DIR").unwrap();
    let generated = Path::new(&out).join("supernodes.rs");
    fs::write(&generated, text).unwrap();
    println!("cargo::rustc-env={SUPERNODES_VAR}={}", generated.display());
}
