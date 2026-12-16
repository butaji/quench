//! Bind the staged rows to stencil places and holes. The planner reads the
//! same family gates as rustc, including both sets for a fused shard.
#![cfg(stencil_build)]

// Every JS frame implements planned property reads.
#[path = "stencil_rows/property.rs"]
mod property;
pub(crate) use property::*;

#[cfg(stencil_family = "numeric")]
#[path = "stencil_rows/flow.rs"]
mod flow;
#[cfg(stencil_family = "numeric")]
pub(crate) use flow::*;

#[cfg(stencil_family = "element")]
#[path = "stencil_rows/elements.rs"]
mod elements;
#[cfg(stencil_family = "element")]
pub(crate) use elements::*;
#[cfg(stencil_family = "heap")]
#[path = "stencil_rows/environment.rs"]
mod environment;
#[cfg(stencil_family = "heap")]
#[path = "stencil_rows/heap.rs"]
mod heap;
#[cfg(stencil_family = "heap")]
#[path = "stencil_rows/keys.rs"]
mod keys;
#[cfg(stencil_family = "staged")]
#[path = "stencil_rows/values.rs"]
mod values;
#[cfg(stencil_family = "staged")]
pub(crate) use values::*;
#[cfg(stencil_family = "heap")]
pub(crate) use {environment::*, heap::*, keys::*};
