//! The value an emitted word has where its operands are constants (`Stage::known`): a fact the
//! stage holds of its own residual, so a row's guard on a constant condition emits no branch
//! (rule 1, fact elimination). Only the exact integer forms a row's tests build are read; any
//! other definition is unknown.

use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use ir::condcodes::IntCC;

/// The bits of `value` in its type's width (zero-extended), where every word it is computed from is a constant.
pub(super) fn constant(dfg: &ir::DataFlowGraph, value: ir::Value) -> Option<u64> {
    let ir::ValueDef::Result(inst, 0) = dfg.value_def(value) else {
        return None;
    };
    let width = dfg.value_type(value).bits();
    let bits = match dfg.insts[inst] {
        ir::InstructionData::UnaryImm {
            opcode: ir::Opcode::Iconst,
            imm,
        } => imm.bits() as u64,
        ir::InstructionData::Binary {
            opcode: ir::Opcode::Band,
            args: [a, b],
        } => {
            // A conjunction with a known zero is zero whatever its other side.
            match (constant(dfg, a), constant(dfg, b)) {
                (Some(0), _) | (_, Some(0)) => 0,
                (a, b) => a? & b?,
            }
        }
        ir::InstructionData::Binary {
            opcode,
            args: [a, b],
        } => {
            let (a, b) = (constant(dfg, a)?, constant(dfg, b)?);
            match opcode {
                ir::Opcode::Bor => a | b,
                ir::Opcode::Bxor => a ^ b,
                ir::Opcode::Iadd => a.wrapping_add(b),
                ir::Opcode::Isub => a.wrapping_sub(b),
                _ => return None,
            }
        }
        ir::InstructionData::IntCompare {
            opcode: ir::Opcode::Icmp,
            args: [a, b],
            cond,
        } => {
            let operand_width = dfg.value_type(a).bits();
            u64::from(holds(
                cond,
                constant(dfg, a)?,
                constant(dfg, b)?,
                operand_width,
            ))
        }
        _ => return None,
    };
    Some(truncate(bits, width))
}

/// `bits` in the low `width` bits.
fn truncate(bits: u64, width: u32) -> u64 {
    if width >= u64::BITS {
        bits
    } else {
        bits & ((1u64 << width) - 1)
    }
}

/// `bits` of a `width`-bit word read as signed.
fn signed(bits: u64, width: u32) -> i64 {
    let shift = u64::BITS - width.min(u64::BITS);
    ((truncate(bits, width) << shift) as i64) >> shift
}

/// Whether `cond` holds of the `width`-bit words `a` and `b`.
fn holds(cond: IntCC, a: u64, b: u64, width: u32) -> bool {
    let (ua, ub, sa, sb) = (
        truncate(a, width),
        truncate(b, width),
        signed(a, width),
        signed(b, width),
    );
    match cond {
        IntCC::Equal => ua == ub,
        IntCC::NotEqual => ua != ub,
        IntCC::SignedLessThan => sa < sb,
        IntCC::SignedLessThanOrEqual => sa <= sb,
        IntCC::SignedGreaterThan => sa > sb,
        IntCC::SignedGreaterThanOrEqual => sa >= sb,
        IntCC::UnsignedLessThan => ua < ub,
        IntCC::UnsignedLessThanOrEqual => ua <= ub,
        IntCC::UnsignedGreaterThan => ua > ub,
        IntCC::UnsignedGreaterThanOrEqual => ua >= ub,
    }
}
