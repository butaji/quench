//! The lane frame's numeric hosts: `NumericFrame` over its operands.

use super::*;
use quench_runtime::staged::{EdgeEvent, FactEdge};

impl<const ACC: u8> NumericFrame<Concrete> for LaneFrame<ACC> {
    /// In place: the call-out takes the operand's value, not the frame (`frame_general_unary`).
    #[inline(always)]
    fn general_unary(
        &mut self,
        _stage: &mut Concrete,
        operator: u32,
        source: Register,
    ) -> Option<(u64, Boxing)> {
        self.frame_general_unary(operator, source)
    }
    /// In place: the call-out takes the operands' values, not the frame (`frame_general_binary`).
    #[inline(always)]
    fn general_binary(&mut self, stage: &mut Concrete, binary: GeneralBinary) -> Option<(u64, Boxing)> {
        self.frame_general_binary(stage, binary)
    }
    /// Run in place: its one caller, `staged::compare`'s out-of-line `vm_word`, already holds the frame by
    /// reference, so a copy (`out_of_line`) would keep nothing in registers and cost two frame copies a call.
    #[inline(always)]
    fn general_decision(&mut self, stage: &mut Concrete, binary: GeneralBinary) -> Option<(u64, Boxing)> {
        self.frame_general_decision(stage, binary)
    }

    const STEP_SHARD: u8 = ACC;
    #[inline(always)]
    fn note_beyond_int32(&mut self, stage: &mut Concrete, left: Operand, right: Operand) {
        let Some((cx, ip)) = self.feedback else {
            return;
        };
        let unread = Value::integer(0).to_bits();
        let pair = (
            Value::from_bits(self.operand_word(stage, left).unwrap_or(unread)),
            Value::from_bits(self.operand_word(stage, right).unwrap_or(unread)),
        );
        // SAFETY: `feedback` names this arithmetic record of the running view, which has a feedback byte.
        unsafe {
            crate::dispatch_fast::operand_feedback::note_unless_int32(
                cx,
                ip,
                pair,
                Value::UNDEFINED,
            )
        };
    }
    /// A register's word, or the constant or local the record names.
    #[inline(always)]
    fn operand_word(&mut self, stage: &mut Concrete, operand: Operand) -> Option<u64> {
        match operand.register_index() {
            Some(register) => Some(self.read(stage, register)),
            None => self.reads.word(operand).map(Value::to_bits),
        }
    }

    #[inline(always)]
    fn int_operand(
        &mut self,
        stage: &mut Concrete,
        operand: Operand,
        _miss: (),
    ) -> Option<Int32<u64>> {
        let edge = FactEdge::at(EdgeEvent::Miss);
        // A register no accumulator stands for: its tag half-word tested in memory
        // (`Registers::int`), not the whole word loaded and masked.
        if ACC == ACC_NONE
            && let Some(register) = operand.register_index()
        {
            if self.operands_int {
                return Some(Int32::by_fact(
                    u64::from(self.registers.get(register).to_bits() as u32),
                    IntFact::int32_home(),
                )); // The operand form fixed int32 homes.
            }
            return self.registers.int(register, &edge); // The staged guard, lowered to the register's two dwords.
        }
        let word = self.operand_word(stage, operand)?;
        Int32::checked(Value::from_bits(word), &edge)
    }

    /// The program constant a constant operand names (`Reads::word`), which the numeric stage folds.
    #[inline(always)]
    fn constant_operand(&mut self, operand: Operand) -> Option<Value> {
        if operand.kind() == Some(quench_runtime::bytecode::OperandKind::Constant) {
            self.reads.word(operand)
        } else {
            None
        }
    }

    #[inline(always)]
    fn number_operand(
        &mut self,
        stage: &mut Concrete,
        operand: Operand,
        _miss: (),
    ) -> Option<Float64<u64>> {
        let word = self.operand_word(stage, operand)?;
        Float64::checked(Value::from_bits(word), &FactEdge::at(EdgeEvent::Miss))
    }

    /// The constructor's live `prototype` link, where the VM proved its `instanceof` steady: the
    /// interpreter reads it from the objects each time, so it needs no dependency.
    #[inline(always)]
    fn stable_prototype(&mut self, _stage: &mut Concrete, constructor: Register) -> Option<u64> {
        let Decisions {
            context, prototype, ..
        } = self.decisions?;
        prototype(context, self.read_value(constructor)).map(u64::from)
    }

    /// ToInt32 of an operand, as the bitwise operators read it: the staged `Int32::guard_truncating`, so the
    /// lane computes no conversion of its own (an int32 is its own, a Boolean its 0 or 1, a Number truncates).
    #[inline(always)]
    fn int32_operand(
        &mut self,
        stage: &mut Concrete,
        operand: Operand,
        miss: (),
    ) -> Option<Int32<u64>> {
        let word = self.operand_word(stage, operand)?;
        Int32::guard_truncating(stage, word, miss, &FactEdge::at(EdgeEvent::Miss))
    }

    #[inline(always)]
    fn prove_number(&mut self, _stage: &mut Concrete, register: Register, _miss: ()) -> Option<()> {
        self.read_value(register).as_number().map(|_| ())
    }

    #[inline(always)]
    fn int_result(&mut self, _stage: &mut Concrete, word: u64) -> u64 {
        Value::integer(word as u32 as i32).to_bits()
    }

    #[inline(always)]
    fn miss(&self) {}
    #[inline(always)]
    fn int_fact(&self) -> Boxing {
        Boxing::Value
    }
    /// The lane's registers hold tagged words, so a Number is defined as its boxed word.
    #[inline(always)]
    fn tagged_number_fact(&self) -> Option<Boxing> {
        Some(Boxing::Value)
    }
    #[inline(always)]
    fn number_fact(&self) -> Boxing {
        Boxing::Double
    }
    /// A row that holds the lane's pure binary (`binary_values`, a generic row's) asks it where its
    /// words leave an operator, as a string key's `"k" + i`: an answer it declines stays unresolved.
    #[inline(always)]
    fn general_operators(&self) -> bool {
        self.binary.is_some()
    }
}
