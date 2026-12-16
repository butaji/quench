//! A Cranelift depth of the one executor. It compiles a block to machine code that runs on the
//! shared frame and the shared [`quench_core::kernel::Code`] ABI, so a transition from Cranelift code
//! to any other depth is the same entry-cell load as every other transition.
//!
//! - [`toy`]: the block description both depths read.
//! - [`rust_base`]: depth 0, Rust functions that interpret the description.
//! - [`lower`]: lowers one block to Cranelift IR and finalizes it.
//! - [`depth`]: [`CraneliftDepth`], the deeper depth.

pub mod depth;
pub mod lower;
pub mod rust_base;
pub mod toy;

pub use depth::CraneliftDepth;
pub use rust_base::RustBase;
pub use toy::{ToyBlocks, ToyLoop};
