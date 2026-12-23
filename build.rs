//! Links the functions a run executes first (src/quench.order): lld places the listed symbols in its order, so a run touches a dense
//! prefix of the seed's text. A symbol the list misses is placed after the rest: a stale list costs pages, not correctness.
//! On x86-64 Linux it also builds the seed `qx build` packs, `seed` beside `quench`: the same program on musl, which starts without glibc's CPU probe.
use std::{env, path::Path, process::Command};

const MUSL: &str = "x86_64-unknown-linux-musl";

fn main() {
    println!("cargo:rerun-if-changed=src/quench.order");
    let var = |name: &str| env::var(name).unwrap_or_default();
    let (target, root) = (var("TARGET"), var("CARGO_MANIFEST_DIR"));
    if var("CARGO_CFG_TARGET_OS") != "linux" { return }
    let wl = if target == MUSL { "" } else { "-Wl," };
    println!("cargo:rustc-link-arg-bin=quench={wl}--symbol-ordering-file={root}/src/quench.order");
    println!("cargo:rustc-link-arg-bin=quench={wl}--no-warn-symbol-ordering");
    if target != "x86_64-unknown-linux-gnu" || var("PROFILE") != "release" { return }
    for f in ["src", "qc/kernel/ops.qc", "qc/kernel/layout.qc", "build.rs", "Cargo.toml", "Cargo.lock", ".cargo/config.toml"] { println!("cargo:rerun-if-changed={f}") }
    // OUT_DIR is target/release/build/qx-HASH/out.
    let out = var("OUT_DIR");
    let release = Path::new(&out).ancestors().nth(3).expect("OUT_DIR lies in the release directory");
    let made = release.join("musl");
    let ok = Command::new(var("CARGO")).current_dir(&root).args(["build", "--release", "--quiet", "--bin", "quench", "--target", MUSL, "--target-dir"]).arg(&made)
        .env_remove("CARGO_ENCODED_RUSTFLAGS").env_remove("RUSTFLAGS").status().is_ok_and(|s| s.success());
    assert!(ok, "the {MUSL} seed did not build: `rustup target add {MUSL}`");
    std::fs::copy(made.join(MUSL).join("release/quench"), release.join("seed")).expect("the seed is copied beside quench");
}
