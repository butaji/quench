//! Forward typed facts (`facts::analyze_text`) pass for online `u-jit` snapshots.

use super::super::super::facts::lengths::Relations;
use super::super::super::facts::ranges::{self, Lookup};
use super::super::super::facts::run::{Model, Point, Seeds, Text};
use super::super::super::facts::{self, Observed};
use super::super::super::osr_compile::{LoopCompile, loop_unit};
use super::super::super::region_facts::{leaders, writes};
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{Constant, Operand, WideInstruction};
use quench_runtime::staged::{Operation, meaning, meaning_facts};
use quench_runtime::typed_ir::{IntRange, IntRangeArithmetic, Type};
use quench_runtime::vm::operations::NumberArithmetic;

pub(in crate::compiled::u_jit) struct AnalysisFacts {
    pub(in crate::compiled::u_jit) no_overflow: BitSet,
    pub(in crate::compiled::u_jit) no_neg_zero: BitSet,
    pub(in crate::compiled::u_jit) non_negative_index: BitSet,
    pub(in crate::compiled::u_jit) within_bounds: BitSet,
}

fn empty_facts(len: usize) -> AnalysisFacts {
    AnalysisFacts {
        no_overflow: BitSet::new(len),
        no_neg_zero: BitSet::new(len),
        non_negative_index: BitSet::new(len),
        within_bounds: BitSet::new(len),
    }
}

pub(super) fn analyze_loop_facts(input: &LoopCompile<'_>, admitted: &BitSet) -> AnalysisFacts {
    analyze_text_facts(
        input.program,
        input.function_id,
        input.region.header as usize,
        input.region.instructions.len(),
        admitted,
    )
}

pub(in crate::compiled::u_jit) fn analyze_text_facts(
    program: &quench_runtime::bytecode::ResidualProgram,
    function_id: u32,
    header: usize,
    len: usize,
    admitted: &BitSet,
) -> AnalysisFacts {
    let mut out = empty_facts(len);
    let function = program.function(function_id as usize);
    if !function.handlers.is_empty() {
        return out;
    }
    let unit = loop_unit(function);
    let blocks = leaders(&unit.instructions);
    let text = Text {
        entry: 0,
        instructions: &unit.instructions,
        leaders: &blocks,
        constants: &program.constants,
        written: &writes,
        own_shape: &|_| None,
        native_calls: true,
        raises: &[],
    };
    let initial = vec![Type::ANY; usize::from(function.registers)];
    let end = header + len;
    let dense = |pc: usize| pc >= header && pc < end && admitted.contains(pc - header);
    let model = Model {
        program,
        unit: &unit,
        generic: &[],
        dense: &dense,
    };
    let seeds = Seeds {
        contracts: &[],
        observed: Observed::NONE,
        entering: &[],
        model: Some(model),
        signless: &[],
    };
    facts::analyze_text(&text, &initial, seeds).replay(&text, seeds, |pc, point| {
        if pc >= header && pc < end {
            record_point_facts(unit.instructions[pc], &program.constants, point, pc - header, &mut out);
        }
    });
    out
}

fn record_point_facts(
    insn: WideInstruction,
    constants: &[Constant],
    point: &Point,
    off: usize,
    out: &mut AnalysisFacts,
) {
    let lookup = ranges::lookup(&point.types, constants);
    if ranges::exact(&lookup, insn).is_some_and(|range| range.fits_int32()) {
        out.no_overflow.insert(off);
    }
    if proves_no_neg_zero(insn, &lookup) {
        out.no_neg_zero.insert(off);
    }
    record_element_facts(insn, &lookup, &point.relations, off, out);
}

fn proves_no_neg_zero(insn: WideInstruction, lookup: Lookup<'_>) -> bool {
    let performed = meaning::performed(insn);
    if let Some((op, _, left, right)) =
        meaning_facts::numeric_arithmetic_operands(performed.as_ref())
    {
        return match op {
            NumberArithmetic::Add | NumberArithmetic::Subtract => true,
            NumberArithmetic::Multiply => {
                let (Some(l), Some(r)) = (lookup(left), lookup(right)) else {
                    return false;
                };
                !IntRange::may_make_negative_zero(op, l, r)
            }
            NumberArithmetic::Divide => false,
        };
    }
    if let Some((left, _)) = meaning_facts::canonical_remainder_operands(performed.as_ref()) {
        return lookup(left).is_some_and(|range| range.min >= 0);
    }
    false
}

fn record_element_facts(
    insn: WideInstruction,
    lookup: Lookup<'_>,
    relations: &Relations,
    off: usize,
    out: &mut AnalysisFacts,
) {
    let Some(decoded) = Operation::<u64, ()>::decode_element(insn) else {
        return;
    };
    let (base_reg, key_op) = match decoded {
        Operation::ElementRead { base, key, .. } => (Some(base), key),
        Operation::ElementReadOperand { key, .. } => (None, key),
        Operation::ElementWrite { base, key, .. } => (Some(base), Operand::register(key)),
        _ => return,
    };
    if lookup(key_op).is_some_and(|range| range.fits_int32() && range.min >= 0) {
        out.non_negative_index.insert(off);
        if let (Some(base_reg), Some(idx_reg)) = (base_reg, key_op.register_index())
            && relations.below.get(idx_reg.index()).copied().flatten() == Some(base_reg)
        {
            out.within_bounds.insert(off);
        }
    }
}
