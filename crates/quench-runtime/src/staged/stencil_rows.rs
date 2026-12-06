//! The stencil projection of the staged rows: each row with its operands bound to a stencil's places
//! and holes, run as the row's own step. A b-jit stencil names these steps and never builds a row,
//! so which operands a stencil instantiates a row over has this one home beside the rows.
#![cfg(stencil_build)]

#[path = "stencil_rows/elements.rs"]
mod elements;
#[path = "stencil_rows/property.rs"]
mod property;
pub(crate) use elements::*;
pub(crate) use property::*;
#[path = "stencil_rows/environment.rs"]
mod environment;
#[allow(unused_imports)]
pub(crate) use environment::*;
#[path = "stencil_rows/heap.rs"]
mod heap;
#[allow(unused_imports)]
pub(crate) use heap::*;
#[path = "stencil_rows/flow.rs"]
mod flow;
#[allow(unused_imports)]
pub(crate) use flow::*;
#[path = "stencil_rows/keys.rs"]
mod keys;
#[allow(unused_imports)]
pub(crate) use keys::*;
#[path = "stencil_rows/values.rs"]
mod values;
#[allow(unused_imports)]
pub(crate) use values::*;
