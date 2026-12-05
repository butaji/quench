//! The specializer's Cranelift stage: `quench_runtime::staged` operations emitted as IR.

use super::*;
use crate::compiled::regions;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::staged::flow::FlowStage;
use quench_runtime::staged::machine::{
    Binary, Extend, Lane, MachineAccess, MachineFlow, MachineScalar, Relation, Unary,
};
use quench_runtime::staged::math::FloatUnary;
use quench_runtime::staged::number_machine as numbers;
use quench_runtime::staged::region::Mutability;
use quench_runtime::staged::{Access, Domain, NumericStage, Stage, Table};
use quench_runtime::vm::operations::{NumberArithmetic, NumberBitwise, NumberRelation};

/// The specializer's stage (`quench_runtime::staged`): each operation emits its residual as Cranelift
/// IR into `builder`, where a guard's failure jumps to its miss block.
pub(crate) struct Emit<'a, 'b> {
    pub(crate) builder: &'a mut FunctionBuilder<'b>,
    /// The property arena's value base (`Table::PropertyValues`), where the operation
    /// addresses a run; a read through a proved layout already holds its address.
    pub(crate) property_values: Option<ir::Value>,
    /// The dispatch payload that holds the slot-observation flag and the object marks the store
    /// barrier's test reads, where the operation stores (`Stage::store_gate`).
    pub(crate) gate: Option<ir::Value>,
    /// The dispatch payload, where the operation may address the arena with no base given
    /// (`property_values` is `None`): `Table::PropertyValues` then reads the payload's property
    /// buffer where it is used, after any call the operation made before it.
    pub(crate) payload: Option<ir::Value>,
}

/// An immediate of the Cranelift stage: a constant, or a value the caller holds as one (a stencil's
/// patch hole, which is an operand until the patcher fills it).
#[derive(Clone, Copy)]
pub(crate) enum EmitImm {
    Const(u64),
    /// Shape recipe `key` of an ahead image (`ic::SYMBOLIC_SHAPE`): the symbol its loader resolves
    /// to the shape's id in the VM it links to, or to an id no record has where it builds none.
    Shape(u32),
    /// A word an ahead image's loader resolves for a holder guard key (`staged::ImageWord`).
    Image(quench_runtime::staged::ImageWord, u32),
}

impl From<u64> for EmitImm {
    fn from(bits: u64) -> Self {
        Self::Const(bits)
    }
}
impl From<u32> for EmitImm {
    fn from(bits: u32) -> Self {
        Self::Const(u64::from(bits))
    }
}

impl Emit<'_, '_> {
    /// Whether the dispatch `payload`'s gate word has its counts bit clear (`STORE_WATCH_COUNTS`):
    /// old records keep no reference counts, so an immediate store needs no barrier log.
    pub(crate) fn counts_clear(&mut self, payload: ir::Value) -> ir::Value {
        let watch = super::super::emit_js_payload_word(
            self.builder,
            payload,
            std::mem::offset_of!(super::super::JsStepDispatch, head.store_watch),
        );
        let counts = self.and_imm(
            watch,
            quench_runtime::staged::layout_offsets::STORE_WATCH_COUNTS,
        );
        self.raw_compare_imm(Relation::Equal, counts, 0)
    }

    /// `imm` as an operand: Cranelift folds a constant operand back into the instruction's immediate.
    fn word(&mut self, imm: EmitImm) -> ir::Value {
        match imm {
            EmitImm::Const(bits) => self.constant(bits),
            EmitImm::Shape(key) => crate::symbol_words::symbol_address(
                self.builder,
                crate::compiled::region_facts::RelocKind::GuardShape as u32,
                key,
            ),
            EmitImm::Image(word, key) => crate::symbol_words::symbol_address(
                self.builder,
                crate::compiled::region_facts::RelocKind::of_image_word(word) as u32,
                key,
            ),
        }
    }
    fn compare(&mut self, relation: Relation, a: ir::Value, b: ir::Value) -> ir::Value {
        self.raw_compare(relation, a, b)
    }
    /// `a` against an immediate at `a`'s own width (`icmp_imm`): a record's 32-bit shape word
    /// against a shape id is a 32-bit test, where an `i64` constant would not verify.
    fn compare_imm(&mut self, relation: Relation, a: ir::Value, imm: EmitImm) -> ir::Value {
        match imm {
            EmitImm::Const(bits) => self.raw_compare_imm(relation, a, bits as i64),
            EmitImm::Shape(_) | EmitImm::Image(..) => {
                let symbol = self.word(imm);
                let b = if self.builder.func.dfg.value_type(a) == ir::types::I32 {
                    self.narrow(symbol)
                } else {
                    symbol
                };
                self.raw_compare(relation, a, b)
            }
        }
    }
    fn widen(&mut self, a: ir::Value) -> ir::Value {
        self.raw_unary(Unary::ZeroExtend(Lane::I64), a)
    }
}

quench_runtime::projection!(Emit<'_, '_> => Emit);

#[path = "emit/stage.rs"]
mod stage;


impl FlowStage for Emit<'_, '_> {
    type Block = ir::Block;
    type Signature = ir::SigRef;
    fn jump(&mut self, block: ir::Block, args: &[ir::Value]) {
        self.goto(block, args);
    }
    fn branch(
        &mut self,
        cond: ir::Value,
        then: (ir::Block, &[ir::Value]),
        otherwise: (ir::Block, &[ir::Value]),
    ) {
        self.branch_if(cond, then, otherwise);
    }
    fn call_entry(
        &mut self,
        signature: ir::SigRef,
        entry: quench_runtime::staged::machine::CallTarget<ir::Value>,
        args: &[ir::Value],
    ) -> (ir::Value, ir::Value) {
        let results = self.call_signature(signature, entry, args);
        (results[0], results[1])
    }
    fn ret(&mut self, values: &[ir::Value]) {
        self.leave(values);
    }
}

impl Emit<'_, '_> {
    fn choose_arms(
        &mut self,
        cond: ir::Value,
        then: impl FnOnce(&mut Self) -> ir::Value,
        otherwise: impl FnOnce(&mut Self) -> ir::Value,
        cold_then: bool,
    ) -> ir::Value {
        let (then_block, else_block, join) = (
            self.builder.create_block(),
            self.builder.create_block(),
            self.builder.create_block(),
        );
        if cold_then {
            self.builder.set_cold_block(then_block);
        }
        self.branch_if(cond, (then_block, &[]), (else_block, &[]));
        self.builder.switch_to_block(then_block);
        self.builder.seal_block(then_block);
        let taken = then(self);
        // The arms' words share one type: an address or a tagged word, or a Number's `f64`.
        let kind = self.builder.func.dfg.value_type(taken);
        let value = self.builder.append_block_param(join, kind);
        self.goto(join, &[taken]);
        self.builder.switch_to_block(else_block);
        self.builder.seal_block(else_block);
        let other = otherwise(self);
        self.goto(join, &[other]);
        self.builder.switch_to_block(join);
        self.builder.seal_block(join);
        value
    }
}

impl NumericStage for Emit<'_, '_> {
    const ORDERED_FIRST: bool = true;
    fn relation(
        &mut self,
        relation: NumberRelation,
        domain: Domain,
        left: ir::Value,
        right: ir::Value,
    ) -> ir::Value {
        numbers::number_relation(self, relation, left, right, domain)
    }
    fn float_arithmetic(
        &mut self,
        operation: NumberArithmetic,
        left: ir::Value,
        right: ir::Value,
    ) -> ir::Value {
        numbers::float_arithmetic(self, operation, left, right)
    }
    fn float_negate(&mut self, value: ir::Value) -> ir::Value {
        self.raw_unary(Unary::FloatNegate, value)
    }
    /// IEEE equality of two binary64 words: a word of an integer lane is read as its bits.
    fn float_eq(&mut self, left: ir::Value, right: ir::Value) -> ir::Value {
        let left = if self.raw_lane(left) == Lane::F64 {
            left
        } else {
            self.f64_from_bits(left)
        };
        let right = if self.raw_lane(right) == Lane::F64 {
            right
        } else {
            self.f64_from_bits(right)
        };
        self.raw_compare(Relation::FloatEqual, left, right)
    }
    fn int_arithmetic(
        &mut self,
        operation: NumberArithmetic,
        left: ir::Value,
        right: ir::Value,
    ) -> (ir::Value, ir::Value) {
        numbers::checked_int32_arithmetic(self, operation, left, right)
    }
    /// The wrapped result alone: plain integer arithmetic, which a small diamond can predicate (no overflow op).
    fn int_wrapping(
        &mut self,
        operation: NumberArithmetic,
        left: ir::Value,
        right: ir::Value,
    ) -> ir::Value {
        numbers::wrapping_int32_arithmetic(self, operation, left, right)
    }
    /// The remainder of two binary64 words: where the integral remainder admits them (`number_machine::
    /// integral_remainder_operands`, the interpreter's bound and rule), its exact i64 form; else the shared leaf
    /// (`numbers::float_remainder`).
    fn float_remainder(&mut self, left: ir::Value, right: ir::Value) -> ir::Value {
        let (dividend, divisor, integral) =
            quench_runtime::staged::number_machine::integral_remainder_operands(self, left, right);
        self.choose_arms(
            integral,
            |stage| {
                quench_runtime::staged::number_machine::integral_remainder_value(
                    stage,
                    (dividend, divisor),
                    left,
                )
            },
            |stage| numbers::float_remainder(stage, left, right),
            false,
        )
    }
    fn integral_remainder(&mut self, left: ir::Value, right: ir::Value) -> (ir::Value, ir::Value) {
        // The u-jit makes the float remainder for every operand (a leaf call it can hold), so its miss is never taken.
        let value = numbers::float_remainder(self, left, right);
        (value, self.i32_constant(0))
    }
    fn int_remainder(&mut self, left: ir::Value, right: ir::Value) -> ir::Value {
        self.raw_binary(Binary::RemainderSigned, left, right)
    }
    fn float_unary(&mut self, operation: FloatUnary, value: ir::Value) -> ir::Value {
        match operation {
            FloatUnary::Floor => self.raw_unary(Unary::Floor, value),
            FloatUnary::Ceil => self.raw_unary(Unary::Ceiling, value),
            FloatUnary::Trunc => self.raw_unary(Unary::Truncate, value),
            FloatUnary::Abs => self.raw_unary(Unary::FloatAbsolute, value),
            FloatUnary::Sqrt => self.raw_unary(Unary::SquareRoot, value),
            FloatUnary::Fround => {
                let single = self.raw_unary(Unary::Demote, value);
                self.raw_unary(Unary::Promote, single)
            }
            FloatUnary::Round => quench_runtime::staged::math::round(self, value),
            FloatUnary::Sign => quench_runtime::staged::math::sign(self, value),
        }
    }
    fn int_multiply(&mut self, left: ir::Value, right: ir::Value) -> ir::Value {
        self.raw_binary(Binary::Mul, left, right)
    }
    /// A 64-bit word's low 32 bits are the int32; the count is over those alone.
    fn int_leading_zeros(&mut self, a: ir::Value) -> ir::Value {
        let a = if self.raw_lane(a) == Lane::I64 {
            self.narrow(a)
        } else {
            a
        };
        self.raw_unary(Unary::LeadingZeros, a)
    }
    fn float_extreme(&mut self, maximum: bool, left: ir::Value, right: ir::Value) -> ir::Value {
        self.raw_binary(
            if maximum {
                Binary::FloatMax
            } else {
                Binary::FloatMin
            },
            left,
            right,
        )
    }
    fn i32_constant(&mut self, value: i32) -> ir::Value {
        self.raw_const(Lane::I32, i64::from(value))
    }
    fn f64_constant(&mut self, value: f64) -> ir::Value {
        self.raw_const(Lane::F64, value.to_bits() as i64)
    }
    fn f64_from_bits(&mut self, bits: ir::Value) -> ir::Value {
        self.raw_unary(Unary::Bitcast(Lane::F64), bits)
    }
    fn narrow(&mut self, a: ir::Value) -> ir::Value {
        self.raw_unary(Unary::Narrow(Lane::I32), a)
    }
    /// An int32 word, whether a 32-bit value or a zero-extended 64-bit one.
    fn i32_to_f64(&mut self, a: ir::Value) -> ir::Value {
        let a = if self.raw_lane(a) == Lane::I64 {
            self.narrow(a)
        } else {
            a
        };
        self.raw_unary(Unary::FromSigned(Lane::F64), a)
    }
    fn u32_to_f64(&mut self, a: ir::Value) -> ir::Value {
        self.raw_unary(Unary::FromUnsigned(Lane::F64), a)
    }
    fn to_int32(&mut self, number: ir::Value, miss: ir::Block) -> Option<ir::Value> {
        Some(emit_number_to_int32(self.builder, number, miss))
    }
    fn int_bitwise(
        &mut self,
        operation: NumberBitwise,
        left: ir::Value,
        right: ir::Value,
    ) -> ir::Value {
        numbers::int32_bitwise(self, operation, left, right)
    }
    fn i32_is_zero(&mut self, a: ir::Value) -> ir::Value {
        self.raw_compare_imm(Relation::Equal, a, 0)
    }
    fn i32_is_negative(&mut self, a: ir::Value) -> ir::Value {
        self.raw_compare_imm(Relation::SignedLess, a, 0)
    }
    fn both(&mut self, a: ir::Value, b: ir::Value) -> ir::Value {
        self.raw_binary(Binary::And, a, b)
    }
    fn either(&mut self, a: ir::Value, b: ir::Value) -> ir::Value {
        self.or(a, b)
    }
    fn cond_word(&mut self, cond: ir::Value) -> ir::Value {
        cond
    }
    fn guard_false(&mut self, cond: ir::Value, miss: ir::Block) -> Option<()> {
        // A condition the stage knows false leaves nowhere: no branch.
        #[cfg(not(test))]
        if self.known(cond) == Some(false) {
            return Some(());
        }
        let passed = self.builder.create_block();
        // The forced-deopt switch counts this guard too: both successors leave.
        #[cfg(test)]
        let passed_or_miss = if crate::compiled::forced_miss::next() {
            miss
        } else {
            passed
        };
        #[cfg(not(test))]
        let passed_or_miss = passed;
        self.branch_if(cond, (miss, &[]), (passed_or_miss, &[]));
        self.builder.switch_to_block(passed);
        Some(())
    }
}

mod effects;
mod fold;
mod gate;
#[cfg(all(test, feature = "jit", target_arch = "x86_64"))]
mod ir_predict_tests;
#[cfg(all(test, feature = "jit"))]
pub(crate) mod tests;
#[cfg(all(test, feature = "jit"))]
mod tier_homomorphism_tests;
