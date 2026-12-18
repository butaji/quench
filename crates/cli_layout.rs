//! Both command-line entry points execute the same runtime. Use its one trained
//! code and constant order, including only the symbols present in each binary.

#[path = "build_write.rs"]
mod build_write;
#[path = "layout_projection.rs"]
mod layout_projection;
pub use layout_projection::project_if_requested;

use crate::link_layout::{self, LinkLayout};
use std::{env, path::PathBuf};

#[path = "runtime_order.rs"]
mod runtime_order;

/// The driver's marker: the link derives its constant-data layout from the code layout. The
/// driver consumes it, so the linker never sees it.
const DATA_ORDER_FLAG: &str = "-Wl,--quench-data-order";

/// Files read only by the CLI linker. Anonymous constants give rustc the
/// binary's dependencies without embedding their bytes or rebuilding the host.
#[derive(Default)]
pub(crate) struct BinaryInputs(String);

impl BinaryInputs {
    pub(crate) fn track(&mut self, name: &str) -> PathBuf {
        use std::fmt::Write;
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(name);
        writeln!(self.0, "const _: &[u8] = include_bytes!({path:?});").unwrap();
        path
    }

    fn emit(self) {
        let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"));
        build_write::write_if_changed(&out.join("cli_link_inputs.rs"), self.0)
            .expect("write CLI link inputs");
    }
}

/// Track the driver and the projector as inputs of the binary that uses them. The constant
/// layout is derived at link time from the code order, so it has no input file of its own.
pub fn link<const EXAMPLES: bool>(binary: &str, mut inputs: BinaryInputs) -> LinkLayout {
    println!("cargo::rerun-if-changed=../cli_layout.rs");
    println!("cargo::rustc-check-cfg=cfg(quench_static_unwinder)");
    println!("cargo::rustc-check-cfg=cfg(quench_static_process)");
    if link_layout::static_runtime() || link_static_process(binary) {
        println!("cargo::rustc-cfg=quench_static_process");
    } else if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux")
        && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu")
    {
        link_static_unwinder();
    }
    let layout = runtime_order::layout::<true>();
    if EXAMPLES {
        for argument in layout.arguments() {
            println!("cargo::rustc-link-arg-examples={argument}");
        }
    }
    if let Some(driver) = layout.driver() {
        inputs.track(driver);
        inputs.track("../../tools/lib/layout-symbols.sh");
        inputs.track("../layout_projection.rs");
        inputs.track("../layout_publish.rs");
        inputs.track("../layout_selector.rs");
        inputs.track("../layout_early.rs");
        inputs.track("../layout_rank.rs");
        inputs.track("../layout_elf.rs");
        if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
            let projector = env::current_exe().expect("locate the Cargo host build script");
            println!("cargo::rustc-env=QUENCH_LAYOUT_PROJECTOR={}", projector.display());
            println!("cargo::rustc-link-arg-bin={binary}={DATA_ORDER_FLAG}");
            if EXAMPLES {
                println!("cargo::rustc-link-arg-examples={DATA_ORDER_FLAG}");
            }
        }
    }
    inputs.emit();
    layout
}

/// The driver's marker: link `binary` as a static process (`tools/ordered-ld/cc`).
const STATIC_PROCESS_FLAG: &str = "-Wl,--quench-static-process";

/// Links the command-line `binary` as a static, non-PIE process on x86-64 GNU/Linux, where the
/// ordering driver is the linker: no program interpreter runs and no shared library is mapped
/// (JS hello, 2026-12-18: 3.78 -> 3.35 MB peak, about 0.8 ms less). Its objects are the ones a
/// dynamic link takes, so the other crates' builds are unchanged; native addons bind to this
/// one C library through the CLI's own addon loader. A target that already links the C runtime
/// statically (`crt-static`) takes the same layout from `link_layout`.
fn link_static_process(binary: &str) -> bool {
    if !static_process_target() {
        return false;
    }
    println!("cargo::rustc-link-arg-bin={binary}={STATIC_PROCESS_FLAG}");
    for flag in link_layout::static_start_flags() {
        println!("cargo::rustc-link-arg-bin={binary}={flag}");
    }
    true
}

/// Whether the target links its CLI binaries as static processes (`link_static_process`): x86-64
/// GNU/Linux. The C library table of such a binary is generated with the static link.
pub fn static_process_target() -> bool {
    env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux")
        && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu")
        && env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64")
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
    println!("cargo::rustc-cfg=quench_static_unwinder");
}
