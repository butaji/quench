//! Exact vector bits and admitted SIMD lane operations; no host SIMD dependency. The operators'
//! semantics are `staged::wasm_simd_lanes` (shared with the b-jit rows); this module adds the
//! `WasmValue` boundary, the kernel table the interpreter reads, and the interpreter's fast paths.

use crate::wasm::unsupported::WasmUnsupported;
use super::{V128_BYTES, WasmValue};
use crate::bytecode::Register;
use crate::staged::wasm_emit;
pub use crate::staged::wasm_simd_lanes::SimdOperator;
pub use crate::staged::wasm_simd_rules::SimdKernel;

/// The wasmparser operator of each SIMD operator, generated from the operator list: a lane
/// operator's lane immediate is read from the instruction.
macro_rules! wasm_operators {
    ($($name:ident $([$lane:ident])? : $width:expr, $left:ident, $right:expr, $result:ident, $family:ident => |$a:ident, $b:ident, $l:ident| $body:expr;)*) => {
        impl SimdOperator {
            pub(super) fn from_wasm(op: &wasmparser::Operator<'_>) -> Option<(Self, u8)> {
                match op {
                    $(wasmparser::Operator::$name $({ $lane })? => Some((Self::$name, [$(*$lane)?].first().copied().unwrap_or(0))),)*
                    _ => None,
                }
            }
        }
    };
}
crate::staged::wasm_lists::simd_operator_list!(wasm_operators);

/// The bytes a shuffle selects from: both operands'.
const SHUFFLE_SOURCE_BYTES: usize = V128_BYTES * 2;
const _: () = assert!(SHUFFLE_SOURCE_BYTES.is_power_of_two());
pub(crate) fn shuffle_indices_valid(indices: &[u8; V128_BYTES]) -> bool {
    indices
        .iter()
        .all(|&index| (index as usize) < SHUFFLE_SOURCE_BYTES)
}

#[derive(Clone, Copy)]
enum TernaryComposition {
    Bitselect,
    MultiplyAdd {
        negate: Option<SimdOperator>,
        multiply: SimdOperator,
        add: SimdOperator,
    },
    DotAdd,
}

macro_rules! ternary_compositions {
    ($($wasm:ident => $composition:expr;)+) => {
        impl TernaryComposition {
            fn from_wasm(op: &wasmparser::Operator<'_>) -> Option<Self> {
                use SimdOperator::*;
                match op { $(wasmparser::Operator::$wasm => Some($composition),)+ _ => None }
            }
        }
    }
}
ternary_compositions! {
    V128Bitselect => Self::Bitselect;
    I8x16RelaxedLaneselect => Self::Bitselect;
    I16x8RelaxedLaneselect => Self::Bitselect;
    I32x4RelaxedLaneselect => Self::Bitselect;
    I64x2RelaxedLaneselect => Self::Bitselect;
    F32x4RelaxedMadd => Self::MultiplyAdd { negate: None, multiply: F32x4Mul, add: F32x4Add };
    F32x4RelaxedNmadd => Self::MultiplyAdd { negate: Some(F32x4Neg), multiply: F32x4Mul, add: F32x4Add };
    F64x2RelaxedMadd => Self::MultiplyAdd { negate: None, multiply: F64x2Mul, add: F64x2Add };
    F64x2RelaxedNmadd => Self::MultiplyAdd { negate: Some(F64x2Neg), multiply: F64x2Mul, add: F64x2Add };
    I32x4RelaxedDotI8x16I7x16AddS => Self::DotAdd;
}

/// Whether `op` lowers through `Lowering::simd_operator`'s pop and push alone, so an aliased
/// operand may be read from its local register: lane operators and shuffles, not the
/// ternary compositions, which write an operand position.
pub(super) fn reads_aliases(op: &wasmparser::Operator<'_>) -> bool {
    SimdOperator::from_wasm(op).is_some() || matches!(op, wasmparser::Operator::I8x16Shuffle { .. })
}

impl super::Lowering<'_> {
    fn emit_simd(
        &mut self,
        op: SimdOperator,
        lane: u8,
        result: Register,
        left: Register,
        right: Option<Register>,
    ) -> Result<(), crate::Diagnostic> {
        self.emit_emission(wasm_emit::simd(result, left, right, op.selector(lane)))
    }
    pub(super) fn simd_operator(
        &mut self,
        operator: &wasmparser::Operator<'_>,
    ) -> Result<bool, crate::Diagnostic> {
        if self.ternary_simd_operator(operator)? {
            return Ok(true);
        }
        if let Some((op, lane)) = SimdOperator::from_wasm(operator) {
            self.lane_simd_operator(op, lane)?;
            return Ok(true);
        }
        match operator {
            wasmparser::Operator::I8x16Shuffle { lanes } => self.shuffle_operator(lanes)?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// A binary or unary lane operator: its operands are popped and its result pushed.
    fn lane_simd_operator(&mut self, op: SimdOperator, lane: u8) -> Result<(), crate::Diagnostic> {
        if SimdOperator::from_selector(op.selector(lane)).is_none() {
            return Err(crate::Diagnostic::unsupported(
                self.name,
                WasmUnsupported::InvalidSimdLane,
            ));
        }
        if self.path == super::Reachability::Dead {
            return Ok(());
        }
        let right = op.right_type().map(|_| self.pop()).transpose()?;
        let left = self.pop()?;
        let result = self.push()?;
        self.emit_simd(op, lane, result, left, right)?;
        self.produced(result);
        Ok(())
    }

    fn shuffle_operator(&mut self, lanes: &[u8; V128_BYTES]) -> Result<(), crate::Diagnostic> {
        if !shuffle_indices_valid(lanes) {
            return Err(crate::Diagnostic::unsupported(
                self.name,
                WasmUnsupported::InvalidSimdShuffle,
            ));
        }
        if self.path == super::Reachability::Dead {
            return Ok(());
        }
        let right = self.pop()?;
        let left = self.pop()?;
        let result = self.push()?;
        let constant = self.scalar_constant(WasmValue::V128(u128::from_le_bytes(*lanes)))?;
        self.emit_emission(wasm_emit::simd_shuffle(result, left, right, constant))?;
        self.produced(result);
        Ok(())
    }
}

impl super::Lowering<'_> {
    fn ternary_simd_operator(
        &mut self,
        op: &wasmparser::Operator<'_>,
    ) -> Result<bool, crate::Diagnostic> {
        let Some(composition) = TernaryComposition::from_wasm(op) else {
            return Ok(false);
        };
        if self.path == super::Reachability::Dead {
            return Ok(true);
        }
        let third = self.pop()?;
        let right = self.pop()?;
        let left = self.pop()?;
        let depth = self.depth;
        self.depth = third.raw() + 1;
        let first = self.push()?;
        self.emit_ternary(composition, [left, right, third, first])?;
        self.depth = depth;
        self.push()?;
        Ok(true)
    }

    /// Composes a ternary operator from SIMD primitives; `[left, right, third, first]` are its
    /// operands and the scratch register.
    fn emit_ternary(
        &mut self,
        composition: TernaryComposition,
        operands: [Register; 4],
    ) -> Result<(), crate::Diagnostic> {
        match composition {
            TernaryComposition::Bitselect => self.emit_bitselect(operands),
            TernaryComposition::MultiplyAdd {
                negate,
                multiply,
                add,
            } => self.emit_multiply_add(operands, negate, multiply, add),
            TernaryComposition::DotAdd => self.emit_dot_add(operands),
        }
    }

    /// A multiply-add: the optional negation of the first operand, its product with the second, then
    /// the sum with the third.
    fn emit_multiply_add(
        &mut self,
        [left, right, third, first]: [Register; 4],
        negate: Option<SimdOperator>,
        multiply: SimdOperator,
        add: SimdOperator,
    ) -> Result<(), crate::Diagnostic> {
        let input = if let Some(negate) = negate {
            self.emit_simd(negate, 0, first, left, None)?;
            first
        } else {
            left
        };
        self.emit_simd(multiply, 0, first, input, Some(right))?;
        self.emit_simd(add, 0, left, first, Some(third))
    }

    /// A dot product added to the third operand: the pairwise sums of the products of the first two.
    fn emit_dot_add(&mut self, [left, right, third, first]: [Register; 4]) -> Result<(), crate::Diagnostic> {
        self.emit_simd(
            SimdOperator::I16x8RelaxedDotI8x16I7x16S,
            0,
            first,
            left,
            Some(right),
        )?;
        self.emit_simd(SimdOperator::I32x4ExtAddPairwiseI16x8S, 0, first, first, None)?;
        self.emit_simd(SimdOperator::I32x4Add, 0, left, first, Some(third))
    }

    fn emit_bitselect(
        &mut self,
        [left, right, third, first]: [Register; 4],
    ) -> Result<(), crate::Diagnostic> {
        let second = self.push()?;
        self.emit_simd(SimdOperator::V128And, 0, first, left, Some(third))?;
        self.emit_simd(SimdOperator::V128AndNot, 0, second, right, Some(third))?;
        self.emit_simd(SimdOperator::V128Or, 0, left, first, Some(second))
    }
}
