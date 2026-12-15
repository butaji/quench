//! Inputs shared by the library generator and the stencil compiler.
#[path = "../stencils/heap_row_list.rs"]
mod heap_row_list;
#[macro_use]
#[path = "../stencils/row_catalog.rs"]
mod row_catalog;
#[allow(dead_code)]
#[path = "../stencils/library.rs"]
pub(super) mod library;
#[allow(dead_code)]
#[path = "../stencils/row_names.rs"]
mod row_names;
use library::TYPED_KINDS;
#[allow(dead_code)]
#[path = "../stencils/supernode_rules.rs"]
pub(super) mod supernode_rules;
#[allow(dead_code)]
#[path = "../../quench-lint/src/catalog.rs"]
pub(super) mod lint_catalog;
#[path = "supernodes.rs"]
pub(super) mod supernodes;

/// Checked by Cargo and by the direct rustc invocations that build each shard.
pub(super) const FAMILY_CFG: &str =
    r#"cfg(stencil_family, values("numeric", "guard", "arith", "math", "bitwise", "heap", "wasm", "regexp", "call"))"#;

pub(super) fn declare_cfg() {
    println!("cargo::rustc-check-cfg=cfg(stencil_build)");
    println!("cargo::rustc-check-cfg={FAMILY_CFG}");
}
