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
#[path = "supernodes.rs"]
pub(super) mod supernodes;
