//! Bind the staged rows to stencil places and holes. The planner reads the
//! same family gates as rustc, including both sets for a fused shard.
#![cfg(stencil_build)]

#[cfg(stencil_family = "array")]
#[path = "stencil_rows/sequence.rs"]
mod sequence;
#[cfg(stencil_family = "array")]
pub(crate) use sequence::step_sequence_length_of;
#[cfg(stencil_family = "element_read")]
#[path = "stencil_rows/element_read.rs"]
mod element_read;
#[cfg(stencil_family = "element_read")]
pub(crate) use element_read::step_element_read_of;
#[cfg(stencil_family = "element_store")]
#[path = "stencil_rows/element_write.rs"]
mod element_write;
#[cfg(stencil_family = "element_store")]
pub(crate) use element_write::step_element_write_of;
#[cfg(stencil_family = "heap")]
#[path = "stencil_rows/environment.rs"]
mod environment;
#[cfg(stencil_family = "heap")]
#[path = "stencil_rows/heap.rs"]
mod heap;
#[cfg(stencil_family = "heap")]
#[path = "stencil_rows/keys.rs"]
mod keys;
#[cfg(any(stencil_family = "heap", stencil_family = "ic", stencil_family = "ic_store", stencil_family = "known"))]
#[path = "stencil_rows/property.rs"]
mod property;
#[cfg(stencil_family = "ic_store")]
#[path = "stencil_rows/property_ic.rs"]
mod property_ic;
#[cfg(stencil_family = "ic_store")]
pub(crate) use property_ic::step_field_set_of;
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
#[cfg(any(stencil_family = "heap", stencil_family = "ic", stencil_family = "ic_store", stencil_family = "known"))]
pub(crate) use property::*;
