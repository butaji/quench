//! Bind the staged rows to stencil places and holes. The planner reads the
//! same family gates as rustc, including both sets for a fused shard.
#![cfg(stencil_build)]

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
#[cfg(any(stencil_family = "heap", stencil_family = "ic", stencil_family = "known"))]
#[path = "stencil_rows/property.rs"]
mod property;
#[cfg(stencil_family = "known")]
#[path = "stencil_rows/known.rs"]
mod known;
#[cfg(stencil_family = "known")]
pub(crate) use known::*;
#[cfg(stencil_family = "staged")]
#[path = "stencil_rows/values.rs"]
mod values;
#[cfg(stencil_family = "staged")]
pub(crate) use values::*;
#[cfg(stencil_family = "heap")]
pub(crate) use {environment::*, heap::*, keys::*};
#[cfg(any(stencil_family = "heap", stencil_family = "ic", stencil_family = "known"))]
pub(crate) use property::*;
