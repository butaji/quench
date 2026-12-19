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

#[path = "../c_library_table.rs"]
mod c_library_table;
#[path = "../cli_layout.rs"]
mod cli_layout;
#[path = "../link_layout.rs"]
mod link_layout;
#[path = "../unwinder_wraps.rs"]
mod unwinder_wraps;

fn main() {
    cli_layout::project_if_requested();
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=../layout_projection.rs");
    println!("cargo::rerun-if-changed=../layout_early.rs");
    println!("cargo::rerun-if-changed=../layout_selector.rs");
    link_binaries_for_target();
}

/// The link arguments of the binaries for the target.
fn link_binaries_for_target() {
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let static_runtime = link_layout::static_runtime();
    let static_process = static_runtime || cli_layout::static_process_target();
    if os == "linux" {
        link_linux_binaries(static_runtime);
    }
    unwinder_wraps::emit("bin=quench");
    unwinder_wraps::emit("tests");
    let layout = cli_layout::link::<false>("quench", BinaryInputs::default());
    if layout.driver().is_some() {
        align_code_to_huge_pages();
    }
    if static_process {
        write_c_library_table();
        if os == "linux"
            && env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64")
            && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu")
        {
            wrap_libc_cold_entries();
        }
    }
}

/// Writes the C library table the static executable registers at start (`src/bin/quench.rs`).
/// A dynamic executable has no table: its addons bind to the shared C library.
fn write_c_library_table() {
    let out = std::path::PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"));
    c_library_table::write_table(&out.join("c_library_table.rs"));
}

/// The Linux link arguments: lazy binding of a dynamic runtime, the deferred crypto probe, and
/// the relocations of a static one.
fn link_linux_binaries(static_runtime: bool) {
    if !static_runtime {
        println!("cargo:rustc-link-arg-bin=quench=-Wl,-z,lazy");
    }
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64")
        && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu")
    {
        defer_crypto_capabilities();
        println!("cargo:rustc-link-arg-bin=quench=-Wl,--icf=safe");
    }
    if static_runtime {
        // The link's relocations stay in the file (never loaded), so `llvm-bolt` can move
        // basic blocks: the qualification build's block layout (`bolt-profile`).
        println!("cargo:rustc-link-arg-bins=-Wl,--emit-relocs");
    }
    println!("cargo::rerun-if-changed=../discard_unwind.rs");
    println!("cargo::rerun-if-env-changed=CARGO_ENCODED_RUSTFLAGS");
    if discard_unwind::profile_aborts() {
        discard_unwind_tables();
    }
}

#[path = "../discard_unwind.rs"]
mod discard_unwind;

fn discard_unwind_tables() {
    let out = std::path::PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"));
    let script = out.join("discard-unwind.ld");
    if std::fs::read_to_string(&script).as_deref().ok() != Some(discard_unwind::DISCARD_UNWIND_TABLES) {
        std::fs::write(&script, discard_unwind::DISCARD_UNWIND_TABLES)
            .expect("write discard-unwind.ld");
    }
    println!("cargo:rustc-link-arg-bin=quench=-Wl,--no-eh-frame-hdr");
    println!("cargo:rustc-link-arg-bin=quench=-Wl,-T,{}", script.display());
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

/// Exempts `.quench.libc_cold` before glibc starts a thread or child with `SIGSEGV` masked.
fn wrap_libc_cold_entries() {
    for sym in ["pthread_create", "posix_spawn", "fork"] {
        println!("cargo:rustc-link-arg-bin=quench=-Wl,--wrap={sym}");
    }
}
