//! The stencil projection of the staged rows: each row with its operands bound to a stencil's places
//! and holes, run as the row's own step. A b-jit stencil names these steps and never builds a row,
//! so which operands a stencil instantiates a row over has this one home beside the rows.
#![cfg(stencil_build)]

mod elements;
mod property;
pub(crate) use elements::*;
pub(crate) use property::*;
mod environment;
#[allow(unused_imports)]
pub(crate) use environment::*;
mod heap;
#[allow(unused_imports)]
pub(crate) use heap::*;
mod flow;
#[allow(unused_imports)]
pub(crate) use flow::*;
mod keys;
#[allow(unused_imports)]
pub(crate) use keys::*;
mod values;
#[allow(unused_imports)]
pub(crate) use values::*;
