//! The staged single-opcode aliases whose operations are crate-private (the Wasm families): each is
//! true for exactly one opcode, whose record decodes to the operation its doc names. The guard
//! `crate_alias_selectors_name_one_row` (`tests/staged_guards/coverage.rs`) runs `crate_alias_failures`,
//! and the debt scan counts these aliases' opcodes as derived only because it does;
//! `alias_selectors_name_one_row` pins the public ones.

use super::wasm_access::WasmAccessOperation;
use super::wasm_float::WasmFloatOperation;
use super::wasm_simd::VectorOperation;
use super::wasm_state::WasmStateOperation;
use super::{Constant, DecodeContext, Operation};
use crate::bytecode::{Op, WideInstruction};

/// The aliases `crate_alias_failures` checks: one per wasm row that has an alias.
const ALIAS_CASES: usize = 11;

/// The slots of a decode context's constant table.
const DECODE_CONTEXT_SLOTS: usize = 4;

/// The number a sampled constant holds: a double (its raw bits are no tag).
const SAMPLE_OFFSET: f64 = 0.5;

/// The immediates each sampled operand triple is decoded with.
const IMMEDIATE_SAMPLES: u32 = 48;

/// The operand triples each immediate is decoded with: a spread of registers and zeros.
const SAMPLE_OPERANDS: [(u16, u16, u16); 3] = [(1, 2, 3), (0, 1, 0), (1, 0, 0)];

type Row = Operation<u64, ()>;
type Is = fn(&Row) -> bool;

/// The pinned aliases: each name, its opcode test and the operations its opcodes must decode to.
const ALIASES: [(&str, fn(Op) -> bool, Is); ALIAS_CASES] = [
    ("wasm_branch_table", super::wasm_branch_table, |o| {
        matches!(o, Operation::BranchTable(_))
    }),
    ("wasm_simd", super::wasm_simd, |o| {
        matches!(o, Operation::WasmVector(VectorOperation::Operator { .. }))
    }),
    ("wasm_simd_shuffle", super::wasm_simd_shuffle, |o| {
        matches!(o, Operation::WasmVector(VectorOperation::Shuffle { .. }))
    }),
    ("wasm_memory_address", super::wasm_memory_address, |o| {
        matches!(
            o,
            Operation::WasmAccess(WasmAccessOperation::EffectiveAddress { .. })
        )
    }),
    ("wasm_memory_load", super::wasm_memory_load, |o| {
        matches!(
            o,
            Operation::WasmAccess(WasmAccessOperation::GenericLoad { .. })
        )
    }),
    ("wasm_memory_store", super::wasm_memory_store, |o| {
        matches!(
            o,
            Operation::WasmAccess(WasmAccessOperation::GenericStore { .. })
        )
    }),
    ("wasm_f64_unary", super::wasm_f64_unary, |o| {
        matches!(o, Operation::WasmFloat(WasmFloatOperation::Unary { .. }))
    }),
    ("wasm_instance_binding", super::wasm_instance_binding, |o| {
        matches!(
            o,
            Operation::WasmState(WasmStateOperation::InstanceBinding { .. })
        )
    }),
    ("wasm_fill_registers", super::wasm_fill_registers, |o| {
        matches!(o, Operation::WasmState(WasmStateOperation::Fill { .. }))
    }),
    (
        "wasm_array_new_defaulted",
        super::wasm_array_new_defaulted,
        |_| true,
    ),
    ("wasm_array_new_fixed", super::wasm_array_new_fixed, |_| {
        true
    }),
];

/// The decode contexts each operand triple is sampled under: no constants, the undefined table,
/// and the offset table.
fn sample_contexts<'a>(
    constants: &'a [Constant],
    offsets: &'a [Constant],
) -> [DecodeContext<'a>; 3] {
    [
        DecodeContext::EMPTY,
        DecodeContext {
            constants,
            constant_at: None,
            method_sites: &[],
        },
        DecodeContext {
            constants: offsets,
            constant_at: None,
            method_sites: &[],
        },
    ]
}

/// The names of the pinned aliases, in order, and every way one fails its pin. Only the coverage
/// guard calls this, once per test run: it is off every execution path.
#[doc(hidden)]
#[cold]
// HAND-WRITTEN [Operation BranchTable; Operation WasmAccess; Operation WasmFloat; Operation WasmState; Operation WasmVector; dispatches per opcode or row]
// Why: maps each wasm operation to its alias check by hand, deciding which operations each alias pins.
// Delete by: the staged rows for the wasm operations should carry their alias pins, so this table of matches becomes a row query.
pub fn crate_alias_failures() -> (Vec<&'static str>, Vec<String>) {
    let constants = [Constant::untyped(crate::Value::UNDEFINED); DECODE_CONTEXT_SLOTS];
    // A generic access's offset is a raw 64-bit constant: a double's bits, which no tag claims.
    let offsets = [Constant::untyped(crate::Value::number(SAMPLE_OFFSET)); DECODE_CONTEXT_SLOTS];
    let contexts = sample_contexts(&constants, &offsets);
    let decodes = |op: Op, is: Is| {
        (0..IMMEDIATE_SAMPLES).any(|imm| {
            SAMPLE_OPERANDS.iter().any(|&(a, b, c)| {
                let record = WideInstruction::new(op, a, b, c, imm);
                contexts
                    .iter()
                    .any(|&context| Row::decode(record, context).is_some_and(|o| is(&o)))
                    || Row::decode_lane(record).is_some_and(|o| is(&o))
            })
        })
    };
    let mut failures = Vec::new();
    for &(name, alias, is) in &ALIASES {
        let (count, first) = (0..Op::COUNT)
            .map(|index| Op::from_index(index).unwrap())
            .filter(|&op| alias(op))
            .fold((0, None), |(n, first), op| (n + 1, first.or(Some(op))));
        match (count, first) {
            // The GC constructions are their step's (`GcStep::of`), which the aliases read: one opcode each.
            (1, Some(_)) if name.starts_with("wasm_array_new") => {}
            (1, Some(op)) if decodes(op, is) => {}
            (1, Some(op)) => failures.push(format!(
                "{name}: {} does not decode to the documented operation",
                Op::NAMES[op as usize]
            )),
            _ => failures.push(format!("{name}: true for {count} opcodes, not one")),
        }
    }
    (ALIASES.iter().map(|(name, ..)| *name).collect(), failures)
}
