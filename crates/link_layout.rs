//! Linux executable layout shared by the crates that ship binaries (`include`d by their build
//! scripts with `#[path]`).
//!
//! A position-dependent executable is relocated at link time: its relocated read-only data
//! stays clean, demand-paged file memory, and the loader reads no dynamic relocation table. On
//! x86-64 Linux the functions a run executes are laid out in a trained order
//! (`link/x86_64-linux*.order` of the including crate), named without crate hashes so a change of
//! dependencies cannot silently disable it; symbols the order names but a build lacks are ignored.

use std::{env, path::Path};

/// The trained symbol orders, one per C runtime linkage, whose builds name symbols differently.
const X86_64_LINUX_ORDER: &str = "link/x86_64-linux.order";
const X86_64_LINUX_STATIC_ORDER: &str = "link/x86_64-linux-static.order";

/// The C runtime's frame registration hooks. A static C runtime's start code (`crtbeginT.o`)
/// registers `.eh_frame` with the unwinder when these weak references resolve, which makes the
/// whole section resident at startup. Production aborts on panic and the unwinder still finds
/// frames through `PT_GNU_EH_FRAME`, so the hooks resolve to null and the start code skips them.
const FRAME_REGISTRATION_HOOKS: &[&str] = &["__register_frame_info", "__deregister_frame_info"];

/// The linker that applies a symbol order.
const ORDERING_LINKER: &str = "ld.lld";

/// Set to `off` to link without the trained symbol order: a build whose code layout owes
/// nothing to a recorded profile (no PGO, BOLT or ordering), for measurements of source
/// changes alone.
const LINK_ORDER_ENV: &str = "QUENCH_LINK_ORDER";
const LINK_ORDER_OFF: &str = "off";

/// Whether the target links the C runtime statically.
pub fn static_runtime() -> bool {
    env::var("CARGO_CFG_TARGET_FEATURE")
        .is_ok_and(|features| features.split(',').any(|feature| feature == "crt-static"))
}

/// The linker driver arguments of this target's executables; `ordered` is false when the build
/// asks to link without the trained order. Cargo binaries get them from `link_binaries`; native
/// images the including crate links later get the same list.
fn order_file_path(file: &str) -> Option<std::path::PathBuf> {
    let manifest = env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
    let base = Path::new(&manifest);
    let direct = base.join(file);
    if direct.is_file() {
        return Some(direct);
    }
    let fallback = base.join("../quench").join(file);
    fallback.is_file().then_some(fallback)
}

fn macos_link_args(ordered: bool) -> Vec<String> {
    if !ordered || env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("aarch64") {
        return Vec::new();
    }
    let Some(order) = order_file_path(X86_64_LINUX_ORDER) else {
        return Vec::new();
    };
    println!("cargo::rerun-if-changed={}", order.display());
    vec![format!("-Wl,-order_file,{}", order.display())]
}

fn linux_link_args(ordered: bool) -> Vec<String> {
    let mut arguments = Vec::new();
    let static_runtime = static_runtime();
    // A static C runtime chooses its own executable kind.
    if static_runtime {
        arguments.extend(
            FRAME_REGISTRATION_HOOKS
                .iter()
                .map(|hook| format!("-Wl,--defsym={hook}=0")),
        );
    } else {
        arguments.push("-no-pie".into());
    }
    let order =
        Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap_or_default()).join(if static_runtime {
            X86_64_LINUX_STATIC_ORDER
        } else {
            X86_64_LINUX_ORDER
        });
    if ordered
        && env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64")
        && order.is_file()
        && on_path(ORDERING_LINKER)
    {
        arguments.push("-fuse-ld=lld".into());
        // The order's names carry no crate hashes: the linker driver resolves them (`tools/ordered-ld/cc`).
        arguments.push(format!("-Wl,--symbol-ordering-file={}", order.display()));
        arguments.push("-Wl,--no-warn-symbol-ordering".into());
    }
    arguments
}

pub fn executable_link_args(ordered: bool) -> Vec<String> {
    println!("cargo::rerun-if-changed={X86_64_LINUX_ORDER}");
    println!("cargo::rerun-if-changed={X86_64_LINUX_STATIC_ORDER}");
    match env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("macos") => macos_link_args(ordered),
        Ok("linux") => linux_link_args(ordered),
        _ => Vec::new(),
    }
}

/// Emits `executable_link_args` for the including crate's binaries and returns them.
pub fn link_binaries(ordered: bool) -> Vec<String> {
    let arguments = executable_link_args(ordered);
    for argument in &arguments {
        println!("cargo::rustc-link-arg-bins={argument}");
    }
    arguments
}

/// Emits `executable_link_args` respecting `QUENCH_LINK_ORDER` and returns them.
pub fn link_binaries_from_env() -> Vec<String> {
    println!("cargo::rerun-if-env-changed={LINK_ORDER_ENV}");
    let ordered = env::var_os(LINK_ORDER_ENV).is_none_or(|value| value != LINK_ORDER_OFF);
    link_binaries(ordered)
}

fn on_path(program: &str) -> bool {
    env::var_os("PATH")
        .is_some_and(|paths| env::split_paths(&paths).any(|dir| dir.join(program).is_file()))
}
