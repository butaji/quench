//! `ArithFrame` implementation and numeric fact specialization for `UjitFrame`.

use quench_edge::{Held, Kind, Pinned};
use quench_emit::codegen::ir;
use quench_runtime::Value;
use quench_runtime::bytecode::{Operand, Register};
use quench_runtime::staged::compare::PairFact;
use quench_runtime::staged::value::is_kind;
use quench_runtime::staged::{
    ArithFrame, Domain, Float64, Frame, Int32, IntOf, NegativeZero, NumberOf, NumberOperation,
    NumericStage, Overflow, Proven, Stage,
};
use quench_runtime::vm::operations::NumberArithmetic;

use crate::compiled::object_slots::Emit;

use super::super::plan::RegRep;
use super::{UjitFrame, emit_unbox_f64};

impl ArithFrame<Emit<'_, '_>> for UjitFrame<'_, '_> {
    type Number = Proven<ir::Value>;

    fn miss(&self) -> ir::Block {
        self.current_miss
    }

    fn int_fact(&self) -> RegRep {
        RegRep::Int32
    }

    fn number_fact(&self) -> RegRep {
        RegRep::Float64 { lua_float: self.plan.exact_mode }
    }

    fn tagged_number_fact(&self) -> Option<RegRep> {
        self.current_tagged_exact.then_some(RegRep::Tagged)
    }

    fn guest_float(&self, register: Register) -> bool {
        matches!(self.plan.rep(register), RegRep::Float64 { lua_float: true })
    }

    fn constant_operand(&mut self, operand: Operand) -> Option<Value> {
        let idx = operand.constant_index()?;
        self.snapshot.constant_value(usize::from(idx))
    }

    fn operand_word(&mut self, stage: &mut Emit<'_, '_>, operand: Operand) -> Option<ir::Value> {
        if let Some(reg) = operand.register_index() {
            return Some(self.tagged(stage, reg));
        }
        let val = self.constant_operand(operand)?;
        Some(stage.constant(val.to_bits()))
    }

    fn held_int(&mut self, stage: &mut Emit<'_, '_>, operand: Operand) -> Option<IntOf<Emit<'_, '_>>> {
        if let Some(reg) = operand.register_index() {
            if self.plan.rep(reg) == RegRep::Int32 {
                let word = self.read_var(stage, reg);
                return Some(Int32::by_fact(Held::pinned(word, Pinned::int32())));
            }
            return None;
        }
        let int_val = self.constant_operand(operand)?.as_int()?;
        let word = stage.i32_constant(int_val);
        Some(Int32::by_fact(Held::pinned(word, Pinned::int32())))
    }

    fn available_int(
        &mut self,
        _stage: &mut Emit<'_, '_>,
        _operand: Operand,
    ) -> Option<IntOf<Emit<'_, '_>>> {
        None
    }

    fn int_operand(
        &mut self,
        stage: &mut Emit<'_, '_>,
        operand: Operand,
        miss: ir::Block,
    ) -> Option<IntOf<Emit<'_, '_>>> {
        if let Some(held) = self.held_int(stage, operand) {
            return Some(held);
        }
        let reg = operand.register_index()?;
        if self.plan.rep(reg) != RegRep::Tagged {
            return None;
        }
        let bits = self.read_var(stage, reg);
        let is_int = is_kind(stage, bits, Kind::Int32);
        stage.guard(is_int, miss)?;
        let narrow = stage.narrow(bits);
        Some(Int32::by_fact(Held::pinned(narrow, Pinned::int32())))
    }

    fn int32_operand(
        &mut self,
        stage: &mut Emit<'_, '_>,
        operand: Operand,
        miss: ir::Block,
    ) -> Option<IntOf<Emit<'_, '_>>> {
        if let Some(held) = self.held_int(stage, operand) {
            return Some(held);
        }
        let num = self.number_operand(stage, operand, miss)?;
        let int_val = stage.to_int32(num.word(), miss)?;
        Some(Int32::by_fact(Held::pinned(int_val, Pinned::int32())))
    }

    fn number_operand(
        &mut self,
        stage: &mut Emit<'_, '_>,
        operand: Operand,
        miss: ir::Block,
    ) -> Option<NumberOf<Emit<'_, '_>>> {
        let f = number_value_word(self, stage, operand, miss)?;
        Some(Float64::by_fact(Held::pinned(f, Pinned::float64())))
    }

    fn prove_number(
        &mut self,
        stage: &mut Emit<'_, '_>,
        register: Register,
        miss: ir::Block,
    ) -> Option<Proven<ir::Value>> {
        match self.plan.rep(register) {
            RegRep::Int32 | RegRep::Float64 { .. } => Some(Proven::of(self.read_var(stage, register))),
            RegRep::Bool => None,
            RegRep::Tagged => {
                let bits = self.read_var(stage, register);
                let int = is_kind(stage, bits, Kind::Int32);
                let double = is_kind(stage, bits, Kind::Double);
                let number = stage.any(int, double);
                stage.guard(number, miss)?;
                Some(Proven::of(bits))
            }
        }
    }

    fn number_by_facts(&self, decoded: NumberOperation) -> NumberOperation {
        specialize_number_op(self, decoded)
    }

    fn static_operands(
        &mut self,
        _stage: &mut Emit<'_, '_>,
        [left, right]: [Operand; 2],
    ) -> Option<PairFact> {
        if is_i32_operand(self, left) && is_i32_operand(self, right) {
            return Some(PairFact::Number(Domain::Int32));
        }
        if is_numeric_operand(self, left) && is_numeric_operand(self, right) {
            return Some(PairFact::Number(Domain::Float64));
        }
        if is_bool_operand(self, left) && is_bool_operand(self, right) {
            return Some(PairFact::Boolean);
        }
        None
    }
}

fn number_value_word(
    frame: &mut UjitFrame<'_, '_>,
    stage: &mut Emit<'_, '_>,
    operand: Operand,
    miss: ir::Block,
) -> Option<ir::Value> {
    if let Some(reg) = operand.register_index() {
        return match frame.plan.rep(reg) {
            RegRep::Float64 { .. } => Some(frame.read_var(stage, reg)),
            RegRep::Int32 => {
                let w = frame.read_var(stage, reg);
                Some(stage.i32_to_f64(w))
            }
            RegRep::Bool => None,
            RegRep::Tagged => {
                let tagged = frame.read_var(stage, reg);
                emit_unbox_f64(stage, tagged, false, miss)
            }
        };
    }
    let num = frame.constant_operand(operand)?.as_number()?;
    Some(stage.f64_constant(num))
}

fn overflow_policy(frame: &UjitFrame<'_, '_>) -> Overflow {
    if frame.snapshot.no_overflow.contains(frame.current_off) {
        Overflow::Impossible
    } else {
        Overflow::Exit
    }
}

fn neg_zero_policy(frame: &UjitFrame<'_, '_>) -> NegativeZero {
    if frame.snapshot.no_neg_zero.contains(frame.current_off) {
        NegativeZero::Ignore
    } else {
        NegativeZero::Exit
    }
}

fn specialize_number_op(frame: &UjitFrame<'_, '_>, decoded: NumberOperation) -> NumberOperation {
    let widened = frame.snapshot.widened.contains(frame.current_off);
    let wrapping = frame.plan.wrapping_i32.contains(frame.current_off);
    match decoded {
        NumberOperation::Arithmetic(mut a)
            if wrapping
                && a.operation != NumberArithmetic::Divide
                && is_i32_operand(frame, a.left)
                && is_i32_operand(frame, a.right) =>
        {
            a.domain = Domain::Int32;
            a.overflow = Overflow::Impossible;
            a.zero = NegativeZero::Ignore;
            NumberOperation::Arithmetic(a)
        }
        NumberOperation::Arithmetic(mut a)
            if !widened
                && a.operation != NumberArithmetic::Divide
                && is_i32_operand(frame, a.left)
                && is_i32_operand(frame, a.right) =>
        {
            a.domain = Domain::Int32;
            a.overflow = overflow_policy(frame);
            a.zero = neg_zero_policy(frame);
            NumberOperation::Arithmetic(a)
        }
        NumberOperation::Unary(mut u) if !widened && is_i32_operand(frame, u.source) => {
            u.domain = Domain::Int32;
            NumberOperation::Unary(u)
        }
        NumberOperation::Remainder(mut r)
            if !widened && is_i32_operand(frame, r.left) && is_i32_operand(frame, r.right) =>
        {
            r.domain = Domain::Int32;
            r.zero = neg_zero_policy(frame);
            NumberOperation::Remainder(r)
        }
        other => specialize_rel_and_inc(frame, widened, other),
    }
}

fn specialize_rel_and_inc(
    frame: &UjitFrame<'_, '_>,
    widened: bool,
    decoded: NumberOperation,
) -> NumberOperation {
    match decoded {
        NumberOperation::Relation(mut r)
            if is_i32_operand(frame, r.left) && is_i32_operand(frame, r.right) =>
        {
            r.domain = Domain::Int32;
            NumberOperation::Relation(r)
        }
        NumberOperation::RelationValue(mut r)
            if is_i32_operand(frame, r.left) && is_i32_operand(frame, r.right) =>
        {
            r.domain = Domain::Int32;
            NumberOperation::RelationValue(r)
        }
        NumberOperation::IncDec(mut id) => {
            id.overflow = if !widened && frame.plan.rep(id.source) == RegRep::Int32 {
                overflow_policy(frame)
            } else {
                Overflow::Widen
            };
            NumberOperation::IncDec(id)
        }
        other => other,
    }
}

fn is_i32_operand(frame: &UjitFrame<'_, '_>, op: Operand) -> bool {
    if let Some(reg) = op.register_index() {
        return frame.plan.rep(reg) == RegRep::Int32;
    }
    op.constant_index()
        .and_then(|idx| frame.snapshot.constant_value(usize::from(idx)))
        .is_some_and(|v| v.as_int().is_some())
}

fn is_bool_operand(frame: &UjitFrame<'_, '_>, op: Operand) -> bool {
    if let Some(reg) = op.register_index() {
        return frame.plan.rep(reg) == RegRep::Bool;
    }
    op.constant_index()
        .and_then(|idx| frame.snapshot.constant_value(usize::from(idx)))
        .is_some_and(|v| v.as_bool().is_some())
}

fn is_numeric_operand(frame: &UjitFrame<'_, '_>, op: Operand) -> bool {
    if let Some(reg) = op.register_index() {
        return matches!(frame.plan.rep(reg), RegRep::Int32 | RegRep::Float64 { .. });
    }
    op.constant_index()
        .and_then(|idx| frame.snapshot.constant_value(usize::from(idx)))
        .is_some_and(|v| v.as_number().is_some())
}
