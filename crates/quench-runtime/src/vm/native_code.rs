//! The plain data of the native code backend: the CPU baselines of AOT images, the code
//! generator's thread, relocatable machine code and the site table's layout. Nothing here names
//! Cranelift; the code generator itself lives in `quench-compiled` (`jit_backend`), which reads
//! and builds these types.

pub mod isa;
pub mod relocatable_code;
pub use quench_layout::site_layout;
pub mod worker;

pub use isa::{IsaBaseline, NativeTarget};
pub use worker::{OffThread, run_in_background};
