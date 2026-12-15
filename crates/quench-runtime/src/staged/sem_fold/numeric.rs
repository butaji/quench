//! `NumericStage` of the summary: each Number primitive is an ALU primitive, and each guard that may leave is a guard
//! primitive; the abstract stage's own answers are the row's.

use super::{Primitive, Summarized, Summary};
use crate::staged::abstract_stage::AbstractValue;
use crate::staged::abstract_word::AbstractCond;
use crate::staged::math::FloatUnary;
use crate::staged::{Domain, NumericStage};
use crate::vm::operations::{NumberArithmetic, NumberBitwise, NumberRelation};

impl<S: Summary> NumericStage for Summarized<S> {
    fn relation(
        &mut self,
        relation: NumberRelation,
        domain: Domain,
        left: AbstractValue,
        right: AbstractValue,
    ) -> AbstractCond {
        self.note(Primitive::Alu);
        self.inner.relation(relation, domain, left, right)
    }
    fn float_arithmetic(
        &mut self,
        operation: NumberArithmetic,
        left: AbstractValue,
        right: AbstractValue,
    ) -> AbstractValue {
        self.note(Primitive::Alu);
        self.inner.float_arithmetic(operation, left, right)
    }
    fn float_negate(&mut self, value: AbstractValue) -> AbstractValue {
        self.note(Primitive::Alu);
        self.inner.float_negate(value)
    }
    fn float_eq(&mut self, left: AbstractValue, right: AbstractValue) -> AbstractCond {
        self.note(Primitive::Alu);
        self.inner.float_eq(left, right)
    }
    fn int_arithmetic(
        &mut self,
        operation: NumberArithmetic,
        left: AbstractValue,
        right: AbstractValue,
    ) -> (AbstractValue, AbstractCond) {
        self.note(Primitive::Alu);
        self.inner.int_arithmetic(operation, left, right)
    }
    fn float_remainder(&mut self, left: AbstractValue, right: AbstractValue) -> AbstractValue {
        self.note(Primitive::Alu);
        self.inner.float_remainder(left, right)
    }
    fn integral_remainder(
        &mut self,
        left: AbstractValue,
        right: AbstractValue,
    ) -> (AbstractValue, AbstractCond) {
        self.note(Primitive::Alu);
        self.inner.integral_remainder(left, right)
    }
    fn int_remainder(&mut self, left: AbstractValue, right: AbstractValue) -> AbstractValue {
        self.note(Primitive::Alu);
        self.inner.int_remainder(left, right)
    }
    fn float_unary(&mut self, operation: FloatUnary, value: AbstractValue) -> AbstractValue {
        self.note(Primitive::Alu);
        self.inner.float_unary(operation, value)
    }
    fn float_extreme(
        &mut self,
        maximum: bool,
        left: AbstractValue,
        right: AbstractValue,
    ) -> AbstractValue {
        self.note(Primitive::Alu);
        self.inner.float_extreme(maximum, left, right)
    }
    fn int_multiply(&mut self, left: AbstractValue, right: AbstractValue) -> AbstractValue {
        self.note(Primitive::Alu);
        self.inner.int_multiply(left, right)
    }
    fn int_leading_zeros(&mut self, value: AbstractValue) -> AbstractValue {
        self.note(Primitive::Alu);
        self.inner.int_leading_zeros(value)
    }
    fn i32_constant(&mut self, value: i32) -> AbstractValue {
        self.inner.i32_constant(value)
    }
    fn f64_constant(&mut self, value: f64) -> AbstractValue {
        self.inner.f64_constant(value)
    }
    fn narrow(&mut self, value: AbstractValue) -> AbstractValue {
        self.note(Primitive::Alu);
        self.inner.narrow(value)
    }
    fn i32_to_f64(&mut self, value: AbstractValue) -> AbstractValue {
        self.note(Primitive::Alu);
        self.inner.i32_to_f64(value)
    }
    fn u32_to_f64(&mut self, value: AbstractValue) -> AbstractValue {
        self.note(Primitive::Alu);
        self.inner.u32_to_f64(value)
    }
    fn to_int32(&mut self, number: AbstractValue, miss: ()) -> Option<AbstractValue> {
        self.note(Primitive::Guard);
        self.inner.to_int32(number, miss)
    }
    fn int_bitwise(
        &mut self,
        operation: NumberBitwise,
        left: AbstractValue,
        right: AbstractValue,
    ) -> AbstractValue {
        self.note(Primitive::Alu);
        self.inner.int_bitwise(operation, left, right)
    }
    fn i32_is_zero(&mut self, value: AbstractValue) -> AbstractCond {
        self.note(Primitive::Alu);
        self.inner.i32_is_zero(value)
    }
    fn i32_is_negative(&mut self, value: AbstractValue) -> AbstractCond {
        self.note(Primitive::Alu);
        self.inner.i32_is_negative(value)
    }
    fn both(&mut self, a: AbstractCond, b: AbstractCond) -> AbstractCond {
        self.note(Primitive::Alu);
        self.inner.both(a, b)
    }
    fn either(&mut self, a: AbstractCond, b: AbstractCond) -> AbstractCond {
        self.note(Primitive::Alu);
        self.inner.either(a, b)
    }
    fn cond_word(&mut self, cond: AbstractCond) -> AbstractValue {
        self.note(Primitive::Alu);
        self.inner.cond_word(cond)
    }
    fn guard_false(&mut self, cond: AbstractCond, miss: ()) -> Option<()> {
        self.note(Primitive::Guard);
        self.inner.guard_false(cond, miss)
    }
}
