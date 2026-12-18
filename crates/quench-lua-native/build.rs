//! Builds the bare `#![no_std]` runtime object `OUT_DIR/lua_bare_rt.o` on x86-64 Linux.

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "../build_mode.rs"]
mod build_mode;

const RT_ENTRY: &str = "src/rt_bare/lib.rs";
const ABI_FILE: &str = "src/abi.rs";
const OUT_OBJ_NAME: &str = "lua_bare_rt.o";
const OUT_DEP_NAME: &str = "lua_bare_rt.d";

fn main() {
    build_mode::configure();
    emit_rerun_inputs();
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"));
    let out_obj = out_dir.join(OUT_OBJ_NAME);
    if should_skip_native_rt() {
        let _ = std::fs::write(&out_obj, []);
        return;
    }
    compile_rt_bare(&out_dir, &out_obj);
}

fn should_skip_native_rt() -> bool {
    if build_mode::CHECK {
        return true;
    }
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    os != "linux" || arch != "x86_64"
}

fn emit_rerun_inputs() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={ABI_FILE}");
    println!("cargo::rerun-if-changed={RT_ENTRY}");
    if let Ok(entries) = std::fs::read_dir("src/rt_bare") {
        let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();
        for path in paths {
            if path.extension().is_some_and(|ext| ext == "rs") {
                println!("cargo::rerun-if-changed={}", path.display());
            }
        }
    }
}

fn compile_rt_bare(out_dir: &Path, out_obj: &Path) {
    let rustc = env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let target = env::var("TARGET").expect("Cargo sets TARGET");
    let dep_path = out_dir.join(OUT_DEP_NAME);
    let mut cmd = Command::new(rustc);
    cmd.args(["--edition", "2024", "--crate-name", "lua_bare_rt"])
        .args(["--crate-type", "lib", "--target", &target])
        .arg(format!("--emit=obj={},dep-info={}", out_obj.display(), dep_path.display()))
        .args(["-C", "panic=abort", "-C", "opt-level=3", "-C", "codegen-units=1"])
        .args(["-C", "debuginfo=0", "-C", "relocation-model=static"])
        .args(["-C", "force-unwind-tables=no", "-C", "code-model=small"])
        .args(["-D", "warnings", RT_ENTRY]);
    let status = cmd.status().expect("invoke rustc for lua_bare_rt");
    assert!(status.success(), "rustc failed building {OUT_OBJ_NAME}");
}
