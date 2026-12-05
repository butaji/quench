//! Compiled-tier regressions: isa lowering.


#[cfg(target_arch = "aarch64")]
use quench_runtime::vm::operations::NumberBitwise;



#[cfg(target_arch = "aarch64")]
#[path = "isa_lowering/logical_shift.rs"]
mod logical_shift;



#[path = "isa_lowering/signed_shift.rs"]
mod signed_shift;

