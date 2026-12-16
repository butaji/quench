//! The bounds check of one scalar or vector access over `WasmMemory`, and the proof that lets an
//! access inside a guarded reservation skip it. The edge that shows an access in range mints the
//! proof (`WasmMemory::reservation`); the checks take the token, never a flag.

use super::wasm::Width;
use super::wasm_memory::{Access, WasmMemory, check_range};

/// The proof that an access's index plus extent lies inside a guarded reservation, so the machine
/// faults where it must and the access needs no check. Only `WasmMemory::reservation` mints one,
/// and only for a guarded memory.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ReservationProof(pub(super) ());

/// The check of an access of `access` at `index + offset`. A `proof` covers the access: the
/// machine faults on it by itself.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn check_access<S: WasmMemory>(
    stage: &mut S,
    access: Access,
    index: S::Word,
    offset: u32,
    proof: Option<ReservationProof>,
) -> Result<(), S::Exit> {
    if proof.is_some() {
        return Ok(());
    }
    let extent = stage.constant(Width::I64, i64::from(offset) + access.bytes as i64);
    check_range(stage, index, extent)
}
