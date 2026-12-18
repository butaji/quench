//! Linux executable layout shared by the crates that ship binaries (`include`d by their build
//! scripts with `#[path]`).
//!
//! A position-dependent executable is relocated at link time: its relocated read-only data
//! stays clean, demand-paged file memory, and the loader reads no dynamic relocation table. On
//! x86-64 Linux the functions a run executes are laid out in a trained order
//! (`x86_64-linux*.order` of the selected directory), named without crate hashes so a change of
//! dependencies cannot silently disable it; symbols the order names but a build lacks are ignored.

use std::{
    env,
    path::{Path, PathBuf},
};

/// The trained symbol order. Symbols are named without crate hashes, so one order serves both
/// C runtime linkages: a static link only adds the C library's own functions.
const X86_64_LINUX_ORDER: &str = "x86_64-linux.order";

/// The C runtime's frame registration hooks. A static C runtime's start code (`crtbeginT.o`)
/// registers `.eh_frame` with the unwinder when these weak references resolve, which makes the
/// whole section resident at startup. Production aborts on panic and the unwinder still finds
/// frames through `PT_GNU_EH_FRAME`, so the hooks resolve to null and the start code skips them.
const FRAME_REGISTRATION_HOOKS: &[&str] = &["__register_frame_info", "__deregister_frame_info"];

/// The linker that applies a symbol order.
const ORDERING_LINKER: &str = "ld.lld";

#[path = "target_crt.rs"]
mod target_crt;
pub use target_crt::static_runtime;

/// Cargo and native images share the flags. An image may prepend its startup
/// functions to the selected order before rendering the same linker options.
#[derive(Default)]
pub struct LinkLayout {
    flags: Vec<String>,
    pub order: Option<PathBuf>,
}

impl LinkLayout {
    /// Only the ordered link reads the symbol resolution driver.
    pub fn driver(&self) -> Option<&'static str> {
        self.order.as_ref().map(|_| "../../tools/ordered-ld/cc")
    }

    pub fn arguments(&self) -> impl Iterator<Item = String> + '_ {
        self.flags
            .iter()
            .cloned()
            .chain(self.order.iter().flat_map(|order| {
                [
                    format!("-Wl,--symbol-ordering-file={}", order.display()),
                    "-Wl,--no-warn-symbol-ordering".into(),
                ]
            }))
    }
}

pub fn link_binaries<const BINS: bool>(order_dir: Option<&str>) -> LinkLayout {
    let mut layout = LinkLayout::default();
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return layout;
    }
    let static_runtime = static_runtime();
    if static_runtime {
        layout.flags.extend(static_start_flags());
    } else {
        layout.flags.push("-no-pie".into());
    }
    let x86_64 = env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64");
    if let Some(directory) = order_dir.filter(|_| x86_64) {
        layout.order =
            order_functions(&mut layout.flags, &format!("{directory}/{X86_64_LINUX_ORDER}"));
    }
    if BINS {
        for argument in layout.arguments() {
            println!("cargo::rustc-link-arg-bins={argument}");
        }
    }
    layout
}

/// The start flags of a statically linked C runtime: its frame registration hooks resolve to
/// null (`FRAME_REGISTRATION_HOOKS`).
pub fn static_start_flags() -> impl Iterator<Item = String> {
    FRAME_REGISTRATION_HOOKS
        .iter()
        .map(|hook| format!("-Wl,--defsym={hook}=0"))
}

fn order_functions(flags: &mut Vec<String>, name: &str) -> Option<PathBuf> {
    println!("cargo::rerun-if-changed={name}");
    let order = Path::new(&env::var_os("CARGO_MANIFEST_DIR")?).join(name);
    if !order.is_file() {
        return None;
    }
    if on_path(ORDERING_LINKER).is_none() {
        let directory = bundled_linker()?;
        flags.push(format!("-B{}/", directory.display()));
    }
    flags.push("-fuse-ld=lld".into());
    flags.push("-Wl,--icf=safe".into());
    Some(order)
}

/// The program `name` on this machine's path.
pub fn on_path(name: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .map(|directory| directory.join(name))
        .find(|path| path.is_file())
}

/// Rust ships an LLD driver for GCC alongside the host libraries. Keep the
/// system linker choice on cross builds and toolchains without that driver.
fn bundled_linker() -> Option<std::path::PathBuf> {
    let target = env::var("TARGET").ok()?;
    if target != "x86_64-unknown-linux-gnu" || target != env::var("HOST").ok()? {
        return None;
    }
    let output = std::process::Command::new(env::var_os("RUSTC")?)
        .args(["--print", "target-libdir"])
        .output()
        .ok()?;
    let lib = std::str::from_utf8(&output.stdout).ok()?.trim();
    let directory = Path::new(lib).parent()?.join("bin/gcc-ld");
    (output.status.success() && directory.join(ORDERING_LINKER).is_file()).then_some(directory)
}
