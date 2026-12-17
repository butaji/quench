//! One order for the host linker and the image compiler.
use crate::link_layout::{self, LinkLayout};
use std::env;

const ORDER_ENV: &str = "QUENCH_LINK_ORDER";
/// Unoptimized (`dev`) builds skip trained page-layout ordering unless explicitly requested.
const UNOPTIMIZED_OPT_LEVEL: &str = "0";
pub const RUNTIME_LINK: &str = "../quench/link";

pub fn layout<const BINS: bool>() -> LinkLayout {
    println!("cargo::rerun-if-changed=../runtime_order.rs");
    println!("cargo::rerun-if-changed=../link_layout.rs");
    println!("cargo::rerun-if-env-changed={ORDER_ENV}");
    let ordered = match env::var_os(ORDER_ENV) {
        Some(value) => value != "off",
        None => env::var("OPT_LEVEL").as_deref() != Ok(UNOPTIMIZED_OPT_LEVEL),
    };
    link_layout::link_binaries::<BINS>(ordered.then_some(RUNTIME_LINK))
}
