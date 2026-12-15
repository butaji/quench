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
