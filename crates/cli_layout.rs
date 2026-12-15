//! Both command-line entry points execute the same runtime. Use its one trained
//! code and constant order, including only the symbols present in each binary.

use crate::link_layout::{self, LinkLayout};
use std::{env, path::PathBuf};

const ORDER_ENV: &str = "QUENCH_LINK_ORDER";
const RUNTIME_LINK: &str = "../quench/link";

/// Track the driver and constant script as inputs of the binary that uses them.
/// Images share the code order but have their own constant layout.
pub fn link(binary: &str, mut track: impl FnMut(&str) -> PathBuf) -> LinkLayout {
    println!("cargo::rerun-if-changed=../cli_layout.rs");
    println!("cargo::rerun-if-changed=../link_layout.rs");
    println!("cargo::rerun-if-env-changed={ORDER_ENV}");
    println!("cargo::rustc-check-cfg=cfg(quench_static_unwinder)");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux")
        && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu")
        && !link_layout::static_runtime()
    {
        link_static_unwinder();
    }
    let ordered = env::var_os(ORDER_ENV).is_none_or(|value| value != "off");
    let layout = link_layout::link_binaries(ordered.then_some(RUNTIME_LINK));
    if let Some(driver) = layout.driver() {
        let driver = track(driver);
        println!("cargo::rerun-if-changed={}", driver.display());
        if !link_layout::static_runtime()
            && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu")
        {
            let data = track(&format!("{RUNTIME_LINK}/x86_64-linux.ld"));
            println!("cargo::rerun-if-changed={}", data.display());
            println!(
                "cargo::rustc-link-arg-bin={binary}=-Wl,-T,{}",
                data.display()
            );
        }
    }
    layout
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
