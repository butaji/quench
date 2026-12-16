//! The vector and lane accesses of linear memory as staged rules over `WasmMemory`: `load_vector`
//! and `store_vector` move the 16 bytes of a v128 access, `load_lane` the zero-extended lane a
//! splat or widening load reads. Each checks its access first, in the order the scalar `load` and
//! `store` keep. Both builds include this file: the interpreter (`wasm_memory_bytes`), the u-jit
//! and the b-jit's stencil rows.
//!
//! The vector loads' rule is here once, keyed by the load's tag in the list's order (`MemoryLoad`
//! in the runtime, `MemoryLoadTag` in the stencils, both generated from `wasm_lists.rs`): the bytes
//! the load reads, and how the value is made of them (`VectorShape`).

use super::wasm_access_check::{ReservationProof, check_access};
use super::wasm_memory::{Access, WasmMemory, WasmMemoryWrite, load};
use super::wasm_simd_lanes::SimdOperator;
use crate::WasmType;

/// The load enum the rule is keyed by: the runtime's `MemoryLoad`, the stencils' `MemoryLoadTag`.
/// Both are generated from the same list, so their variants have the same names.
#[cfg(stencil_build)]
use crate::wasm_layout::MemoryLoadTag as Load;
#[cfg(not(stencil_build))]
use crate::wasm::memory::MemoryLoad as Load;

/// How a vector load makes its value from the zero-extended lane word it reads.
#[derive(Clone, Copy)]
pub(crate) enum VectorShape {
    /// The word is the value (a whole v128).
    Plain,
    /// The word is the value, the upper bits zero.
    Zero,
    /// The operator widens the word's lanes.
    Extend(SimdOperator),
    /// The operator splats the word's lane.
    Splat(SimdOperator),
}

/// A vector load's rule: the bytes it reads and the shape of its value.
#[derive(Clone, Copy)]
pub(crate) struct VectorLoad {
    pub(crate) bytes: usize,
    pub(crate) shape: VectorShape,
}

impl VectorLoad {
    /// The value of the load of the zero-extended lane `word` (its `bytes` bytes).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn value(self, word: u64) -> u128 {
        match self.shape {
            VectorShape::Plain | VectorShape::Zero => u128::from(word),
            VectorShape::Extend(operator) | VectorShape::Splat(operator) => {
                operator.bits(u128::from(word), 0, 0)
            }
        }
    }
}

/// The bytes of a v128, of a 64-bit half (an extending load's source), of a 32-bit and of a 16-bit
/// lane.
const V128_BYTES: usize = 16;
const DOUBLE_WORD_BYTES: usize = 8;
const WORD_BYTES: usize = 4;
const HALF_WORD_BYTES: usize = 2;

/// The rule of the vector load `tag`, in `MemoryLoad` tag order. Total: a tag that is no vector load
/// takes the fallback arm below, which the runtime never asks for.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) const fn vector_load(tag: u32) -> VectorLoad {
    if tag == Load::V128Load as u32 {
        VectorLoad { bytes: V128_BYTES, shape: VectorShape::Plain }
    } else if let Some(load) = extending_load(tag) {
        load
    } else if let Some(load) = splat_load(tag) {
        load
    } else if let Some(load) = zero_load(tag) {
        load
    } else {
        // Not a vector load: the b-jit's row family instantiates its rows for every SIMD operator
        // tag, and these instances never run. They read the 64-bit word as it is.
        VectorLoad { bytes: DOUBLE_WORD_BYTES, shape: VectorShape::Plain }
    }
}

/// The rule of a load that widens a 64-bit half of its source into lanes.
const fn extending_load(tag: u32) -> Option<VectorLoad> {
    let (bytes, operator) = if tag == Load::V128Load8x8S as u32 {
        (DOUBLE_WORD_BYTES, SimdOperator::I16x8ExtendLowI8x16S)
    } else if tag == Load::V128Load8x8U as u32 {
        (DOUBLE_WORD_BYTES, SimdOperator::I16x8ExtendLowI8x16U)
    } else if tag == Load::V128Load16x4S as u32 {
        (DOUBLE_WORD_BYTES, SimdOperator::I32x4ExtendLowI16x8S)
    } else if tag == Load::V128Load16x4U as u32 {
        (DOUBLE_WORD_BYTES, SimdOperator::I32x4ExtendLowI16x8U)
    } else if tag == Load::V128Load32x2S as u32 {
        (DOUBLE_WORD_BYTES, SimdOperator::I64x2ExtendLowI32x4S)
    } else if tag == Load::V128Load32x2U as u32 {
        (DOUBLE_WORD_BYTES, SimdOperator::I64x2ExtendLowI32x4U)
    } else {
        return None;
    };
    Some(VectorLoad { bytes, shape: VectorShape::Extend(operator) })
}

/// The rule of a load that splats one lane of its source across a v128.
const fn splat_load(tag: u32) -> Option<VectorLoad> {
    let (bytes, operator) = if tag == Load::V128Load8Splat as u32 {
        (1, SimdOperator::I8x16Splat)
    } else if tag == Load::V128Load16Splat as u32 {
        (HALF_WORD_BYTES, SimdOperator::I16x8Splat)
    } else if tag == Load::V128Load32Splat as u32 {
        (WORD_BYTES, SimdOperator::I32x4Splat)
    } else if tag == Load::V128Load64Splat as u32 {
        (DOUBLE_WORD_BYTES, SimdOperator::I64x2Splat)
    } else {
        return None;
    };
    Some(VectorLoad { bytes, shape: VectorShape::Splat(operator) })
}

/// The rule of a load that reads one lane into the low bits of a v128, the rest zero.
const fn zero_load(tag: u32) -> Option<VectorLoad> {
    if tag == Load::V128Load32Zero as u32 {
        Some(VectorLoad { bytes: WORD_BYTES, shape: VectorShape::Zero })
    } else if tag == Load::V128Load64Zero as u32 {
        Some(VectorLoad { bytes: DOUBLE_WORD_BYTES, shape: VectorShape::Zero })
    } else {
        None
    }
}

/// The v128 at `index + offset`: the check of `Access::VECTOR`, then the 16 bytes.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn load_vector<S: WasmMemory>(
    stage: &mut S,
    index: S::Word,
    offset: u32,
    proof: Option<ReservationProof>,
) -> Result<S::Vector, S::Exit> {
    check_access(stage, Access::VECTOR, index, offset, proof)?;
    Ok(stage.memory_load_vector(index, offset))
}

/// Writes the v128 `value` at `index + offset`: the check of `Access::VECTOR`, then the 16 bytes.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn store_vector<S: WasmMemoryWrite>(
    stage: &mut S,
    index: S::Word,
    offset: u32,
    value: S::Vector,
    proof: Option<ReservationProof>,
) -> Result<(), S::Exit> {
    check_access(stage, Access::VECTOR, index, offset, proof)?;
    stage.memory_store_vector(index, offset, value);
    Ok(())
}

/// The access of a lane of `bytes` bytes (1, 2, 4 or 8) that a splat or widening load reads: its
/// word zero-extended to 64 bits.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) const fn lane(bytes: usize) -> Access {
    Access {
        ty: WasmType::I64,
        bytes,
        signed: false,
    }
}

/// The zero-extended lane of `bytes` bytes at `index + offset`: the staged `load` of `lane`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn load_lane<S: WasmMemory>(
    stage: &mut S,
    bytes: usize,
    index: S::Word,
    offset: u32,
    proof: Option<ReservationProof>,
) -> Result<S::Word, S::Exit> {
    load(stage, lane(bytes), index, offset, proof)
}
