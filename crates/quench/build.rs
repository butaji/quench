//! Links the Linux executable at a fixed address: a position-independent executable relocates
//! its pointer tables (`.data.rel.ro`) at every start, dirtying about 1.3 MiB and reading 1 MiB
//! of relocation records, which shows in every process's resident set.
//!
//! On x86-64 Linux the functions the layout corpus executes are laid out first, by how many
//! corpus programs execute them and then by exactly which, each program profiled with an
//! empty and with a warm compile cache (`link/x86_64-linux.order`, written by
//! `tools/link-order.sh` through `quench-symbols`' `symbol-order --sets`, never from a
//! scored bench). A run touches whole pages, so executed code scattered among cold code keeps
//! the cold neighbours' pages resident. Symbols the order names but a build lacks are ignored, so code changes
//! erode the layout silently: retrain the order when start-up RSS rises. Symbol names
//! carry crate hashes, which change with the exact compiler release: `rust-toolchain.toml`
//! names one, and an order is trained with it.

use cli_layout::BinaryInputs;
use std::env;

#[path = "../cli_layout.rs"]
mod cli_layout;
#[path = "../link_layout.rs"]
mod link_layout;

/// The Node-API functions `process.dlopen`ed addons import from the executable.
const NODE_API_DYNAMIC_LIST: &str = "link/node-api.dynamic-list";

fn main() {
    cli_layout::project_if_requested();
    println!("cargo:rerun-if-changed=build.rs");
    link_binaries_for_target();
}

/// The link arguments of the binaries for the target.
fn link_binaries_for_target() {
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let static_runtime = link_layout::static_runtime();
    let mut inputs = BinaryInputs::default();
    if os == "linux" {
        link_linux_binaries(static_runtime, &mut inputs);
    }
    let layout = cli_layout::link::<false>("quench", inputs);
    if layout.driver().is_some() {
        align_code_to_huge_pages();
    }
}

/// The Linux link arguments: the dynamic list of a dynamic runtime, the
/// deferred crypto probe, and the relocations of a static one.
fn link_linux_binaries(static_runtime: bool, inputs: &mut BinaryInputs) {
    if !static_runtime {
        let list = inputs.track(NODE_API_DYNAMIC_LIST);
        println!(
            "cargo:rustc-link-arg-bins=-Wl,--dynamic-list={}",
            list.display()
        );
        println!("cargo:rustc-link-arg-bin=quench=-Wl,-z,lazy");
    }
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64")
        && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu")
    {
        defer_crypto_capabilities();
    }
    if static_runtime {
        // The link's relocations stay in the file (never loaded), so `llvm-bolt` can move
        // basic blocks: the qualification build's block layout (`bolt-profile`).
        println!("cargo:rustc-link-arg-bins=-Wl,--emit-relocs");
    }
}

/// The x86_64 huge page, 2 MiB.
const HUGE_PAGE_OPTION: &str = "-Wl,-z,max-page-size=0x200000";

/// Starts each of the CLI's segments on a huge page boundary, in the file as in memory, so the
/// trained order's start block, first in the code segment, lies in one huge page. The file grows
/// by the padding, which no run reads (P0, 2026-11-29: 104 -> 108 MB); compiled images keep the
/// default layout.
fn align_code_to_huge_pages() {
    println!("cargo:rustc-link-arg-bin=quench={HUGE_PAGE_OPTION}");
    println!("cargo:rustc-link-arg-bin=quench=-Wl,-z,separate-loadable-segments");
}

/// The CLI's own capability probe of the static OpenSSL (`src/bin/quench.rs`, `crypto_capabilities`)
/// stands in for the one its archive runs from `.init`, before `main`: every link reference to the
/// probe goes to the CLI's wrapper, which runs it once crypto first initializes.
fn defer_crypto_capabilities() {
    println!("cargo:rustc-link-arg-bin=quench=-Wl,--wrap=OPENSSL_cpuid_setup");
}
