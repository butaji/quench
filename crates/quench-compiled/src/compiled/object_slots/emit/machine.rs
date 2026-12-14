//! The specializer stage's machine: `Emit` is a `Stage` over its builder's primitives, and the
//! scalar operations a stage's rules bound with `MachineScalar` run on the builder (`quench_emit`).

use super::Emit;
use cranelift_codegen::ir;
use quench_runtime::staged::machine::{Binary, Lane, Machine, MachineScalar, Relation, Staged, Unary};

impl Machine for Emit<'_, '_> {
    type Word = ir::Value;
}

impl MachineScalar for Emit<'_, '_> {
    fn raw_lane(&mut self, staged: Staged, value: ir::Value) -> Lane {
        self.machine().raw_lane(staged, value)
    }

    fn raw_const(&mut self, staged: Staged, lane: Lane, bits: i64) -> ir::Value {
        self.machine().raw_const(staged, lane, bits)
    }

    fn raw_binary(&mut self, staged: Staged, operation: Binary, a: ir::Value, b: ir::Value) -> ir::Value {
        self.machine().raw_binary(staged, operation, a, b)
    }

    fn raw_binary_overflow(&mut self, staged: Staged, operation: Binary, a: ir::Value, b: ir::Value) -> (ir::Value, ir::Value) {
        self.machine().raw_binary_overflow(staged, operation, a, b)
    }

    fn raw_compare(&mut self, staged: Staged, relation: Relation, a: ir::Value, b: ir::Value) -> ir::Value {
        self.machine().raw_compare(staged, relation, a, b)
    }

    fn raw_compare_imm(&mut self, staged: Staged, relation: Relation, a: ir::Value, bits: i64) -> ir::Value {
        self.machine().raw_compare_imm(staged, relation, a, bits)
    }

    fn raw_select(&mut self, staged: Staged, cond: ir::Value, then: ir::Value, otherwise: ir::Value) -> ir::Value {
        self.machine().raw_select(staged, cond, then, otherwise)
    }

    fn raw_unary(&mut self, staged: Staged, operation: Unary, a: ir::Value) -> ir::Value {
        self.machine().raw_unary(staged, operation, a)
    }
}
