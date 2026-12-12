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

use std::{
    env,
    path::{Path, PathBuf},
};

#[path = "../link_layout.rs"]
mod link_layout;

/// The Node-API functions `process.dlopen`ed addons import from the executable.
const NODE_API_DYNAMIC_LIST: &str = "link/node-api.dynamic-list";

/// The fields of OpenSSL 3's `OPENSSL_VERSION_NUMBER` (0xMNN00PP0).
const OPENSSL_MAJOR_SHIFT: u32 = 28;
const OPENSSL_MINOR_SHIFT: u32 = 20;
const OPENSSL_PATCH_SHIFT: u32 = 4;
const OPENSSL_FIELD_MASK: u64 = 0xff;
/// The radix of `DEP_OPENSSL_VERSION_NUMBER`, which the `openssl` build script writes in hexadecimal.
const OPENSSL_VERSION_RADIX: u32 = 16;
/// The first OpenSSL version number with the provider interface (OpenSSL 3.0.0).
const OPENSSL_PROVIDER_VERSION_NUMBER: u64 = 0x3000_0000;

/// Set to `off` to link without the trained symbol order: a build whose code layout owes
/// nothing to a recorded profile (no PGO, BOLT or ordering), for measurements of source
/// changes alone.
const LINK_ORDER_ENV: &str = "QUENCH_LINK_ORDER";
const LINK_ORDER_OFF: &str = "off";

fn main() {
    configure_openssl_version();
    configure_icu();
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../link_layout.rs");
    println!("cargo:rerun-if-changed={NODE_API_DYNAMIC_LIST}");
    println!("cargo:rerun-if-env-changed={LINK_ORDER_ENV}");
    configure_openssl_engine();
    link_binaries_for_target();
}

/// The linked OpenSSL's provider interface and its version, as `process.versions.openssl`.
fn configure_openssl_version() {
    println!("cargo:rustc-check-cfg=cfg(quench_openssl_provider)");
    println!("cargo:rerun-if-env-changed=DEP_OPENSSL_VERSION_NUMBER");
    let version_number = std::env::var("DEP_OPENSSL_VERSION_NUMBER")
        .ok()
        .and_then(|v| u64::from_str_radix(&v, OPENSSL_VERSION_RADIX).ok());
    let provider = version_number.is_some_and(|v| v >= OPENSSL_PROVIDER_VERSION_NUMBER);
    if provider {
        println!("cargo:rustc-cfg=quench_openssl_provider");
    }
    // `process.versions.openssl`: the linked library's MAJOR.MINOR.PATCH, from its
    // OPENSSL_VERSION_NUMBER (0xMNN00PP0 since OpenSSL 3).
    let version = version_number.map_or_else(String::new, |number| {
        format!(
            "{}.{}.{}",
            number >> OPENSSL_MAJOR_SHIFT,
            (number >> OPENSSL_MINOR_SHIFT) & OPENSSL_FIELD_MASK,
            (number >> OPENSSL_PATCH_SHIFT) & OPENSSL_FIELD_MASK
        )
    });
    println!("cargo:rustc-env=QUENCH_OPENSSL_VERSION={version}");
}

/// Whether the linked OpenSSL has an engine interface (`quench_openssl_engine`).
fn configure_openssl_engine() {
    println!("cargo:rustc-check-cfg=cfg(quench_openssl_engine)");
    println!("cargo:rerun-if-env-changed=DEP_OPENSSL_CONF");
    let configuration = std::env::var("DEP_OPENSSL_CONF").unwrap_or_default();
    let alternative = std::env::var_os("DEP_OPENSSL_BORINGSSL").is_some()
        || std::env::var_os("DEP_OPENSSL_AWSLC").is_some();
    if !alternative
        && !configuration
            .split(',')
            .any(|option| option == "OPENSSL_NO_ENGINE")
    {
        println!("cargo:rustc-cfg=quench_openssl_engine");
    }
}

/// The link arguments of the binaries for the target, then the link order's export.
fn link_binaries_for_target() {
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let static_runtime = link_layout::static_runtime();
    if os == "linux" {
        link_linux_binaries(static_runtime);
    }
    let arguments = link_layout::link_binaries(
        env::var_os(LINK_ORDER_ENV).is_none_or(|value| value != LINK_ORDER_OFF),
    );
    if arguments
        .iter()
        .any(|argument| argument.starts_with(ORDER_OPTION))
    {
        align_code_to_huge_pages();
    }
    export_link_arguments(&arguments);
}

/// The Linux link arguments: the dynamic list and the unwinder of a dynamic runtime, the
/// deferred crypto probe, and the relocations of a static one.
fn link_linux_binaries(static_runtime: bool) {
    if !static_runtime {
        let list = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap_or_default())
            .join(NODE_API_DYNAMIC_LIST);
        println!(
            "cargo:rustc-link-arg-bins=-Wl,--dynamic-list={}",
            list.display()
        );
        if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
            link_static_unwinder();
        }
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

/// The x86_64 huge page, 2 MiB (`host::start_text::HUGE_PAGE_BYTES`).
const HUGE_PAGE_OPTION: &str = "-Wl,-z,max-page-size=0x200000";

/// Starts each of the CLI's segments on a huge page boundary, in the file as in memory, so the
/// trained order's start block, first in the code segment, lies in one huge page
/// (`host::start_text`). The file grows by the padding, which no run reads (P0, 2026-11-29:
/// 104 -> 108 MB); compiled images keep the default layout.
fn align_code_to_huge_pages() {
    println!("cargo:rustc-link-arg-bin=quench={HUGE_PAGE_OPTION}");
    println!("cargo:rustc-link-arg-bin=quench=-Wl,-z,separate-loadable-segments");
}

/// The C compiler's static unwinder, which `-static-libgcc` links.
const STATIC_UNWINDER: &str = "libgcc_eh.a";

/// Links the unwinder from the C compiler's archive (`STATIC_UNWINDER`) ahead of the shared
/// `libgcc_s` the standard library names, so the loader neither maps nor relocates it at every
/// start (P0, x86_64, 2026-11-29: 0.1 ms and 100 KB resident of a 3.1 ms start). The linker
/// takes each symbol from the first definition it meets, this archive, and drops the shared
/// library as unneeded. Without the archive the link keeps `libgcc_s`.
fn link_static_unwinder() {
    let Ok(output) = std::process::Command::new("cc")
        .arg(format!("-print-file-name={STATIC_UNWINDER}"))
        .output()
    else {
        return;
    };
    let path = std::path::PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    let Some(directory) = path
        .parent()
        .filter(|_| path.is_absolute() && path.is_file())
    else {
        return;
    };
    println!("cargo:rustc-link-search=native={}", directory.display());
    println!("cargo:rustc-link-lib=static:+verbatim={STATIC_UNWINDER}");
}

/// The CLI's own capability probe of the static OpenSSL (`src/bin/quench.rs`, `crypto_capabilities`)
/// stands in for the one its archive runs from `.init`, before `main`: every link reference to the
/// probe goes to the CLI's wrapper, which runs it once crypto first initializes.
fn defer_crypto_capabilities() {
    println!("cargo:rustc-link-arg-bin=quench=-Wl,--wrap=OPENSSL_cpuid_setup");
}

/// The functions a compiled image's start executes (`tools/image-link-order.sh`): the bootstrap
/// restore and the native entry, which the CLI's corpus never runs.
const IMAGE_ORDER: &str = "link/x86_64-linux-image.order";

/// The linker option that names a symbol order.
const ORDER_OPTION: &str = "-Wl,--symbol-ordering-file=";

/// `quench compile` links native images as this crate's binaries are linked (`aot/link.rs`),
/// with the image start's functions laid ahead of the run order (the linker takes one order).
fn export_link_arguments(arguments: &[String]) {
    println!("cargo::rerun-if-changed={IMAGE_ORDER}");
    let out = PathBuf::from(env::var("OUT_DIR").expect("Cargo sets OUT_DIR"));
    let image_order =
        Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap_or_default()).join(IMAGE_ORDER);
    let arguments: Vec<String> = arguments
        .iter()
        .map(|argument| {
            let (Some(run_order), Ok(start)) = (
                argument.strip_prefix(ORDER_OPTION),
                std::fs::read_to_string(&image_order),
            ) else {
                return argument.clone();
            };
            let run = std::fs::read_to_string(run_order).expect("read the run link order");
            let mut seen = std::collections::HashSet::new();
            let combined: String = start
                .lines()
                .chain(run.lines())
                .filter(|symbol| seen.insert(*symbol))
                .map(|symbol| format!("{symbol}\n"))
                .collect();
            let path = out.join("image.order");
            std::fs::write(&path, combined).expect("write the image link order");
            format!("{ORDER_OPTION}{}", path.display())
        })
        .collect();
    std::fs::write(
        out.join("executable_link_args.rs"),
        format!("&{arguments:?}"),
    )
    .expect("write executable link arguments");
}

/// Legacy TextDecoder mappings follow ICU, as Node does. Hosts without ICU
/// retain the portable Unicode and single-byte decoders.
fn configure_icu() {
    println!("cargo:rustc-check-cfg=cfg(quench_icu)");
    let Ok(library) = pkg_config::Config::new()
        .cargo_metadata(false)
        .probe("icu-uc")
    else {
        return;
    };
    let Some(major) = library
        .version
        .split('.')
        .next()
        .filter(|major| !major.is_empty() && major.bytes().all(|byte| byte.is_ascii_digit()))
    else {
        return;
    };
    println!("cargo:rustc-cfg=quench_icu");
    println!("cargo:rustc-env=QUENCH_ICU_MAJOR={major}");
    println!("cargo:rustc-env=QUENCH_ICU_VERSION={}", library.version);
    for directory in library.link_paths {
        println!("cargo:rustc-link-search=native={}", directory.display());
    }
    for name in library.libs {
        println!("cargo:rustc-link-lib={name}");
    }
}
