use super::*;
use crate::staged::{Frame as _, NumericFrame};

impl NumericFrame<Concrete> for InterpreterFrame<'_> {
    /// The VM's unary operator of the register `source` at the frame's site. A raise is stashed for the runner.
    #[inline(always)]
    fn general_unary(
        &mut self,
        _stage: &mut Concrete,
        operator: u32,
        source: Register,
    ) -> Option<(u64, InterpreterFact)> {
        let (program, owner) = (self.program, self.site.owner);
        let vm = self.vm();
        let operand = vm.owner_register(owner, source);
        let result = vm.unary(program, operator, operand);
        crate::vm::call_out::stash_raise(&mut self.raised, result)
            .map(|value| (value.to_bits(), InterpreterFact::Value))
    }

    /// The VM's numeric update of the register `source` at the frame's site. A raise is stashed for the runner.
    #[inline(always)]
    fn general_update(
        &mut self,
        _stage: &mut Concrete,
        update: crate::staged::NumericUpdate,
        source: Register,
    ) -> Option<(u64, InterpreterFact)> {
        let (program, owner) = (self.program, self.site.owner);
        let vm = self.vm();
        let operand = vm.owner_register(owner, source);
        let result = vm.numeric_update_of(program, update, operand);
        crate::vm::call_out::stash_raise(&mut self.raised, result)
            .map(|value| (value.to_bits(), InterpreterFact::Value))
    }

    /// An int32 operand's word, from its register's tagged word.
    #[inline(always)]
    fn int_operand(
        &mut self,
        stage: &mut Concrete,
        operand: Operand,
        _miss: (),
    ) -> Option<crate::staged::Int32<u64>> {
        let word = self.operand_word(stage, operand)?;
        crate::staged::Int32::checked(Value::from_bits(word))
    }

    #[inline(always)]
    fn number_operand(
        &mut self,
        stage: &mut Concrete,
        operand: Operand,
        _miss: (),
    ) -> Option<crate::staged::Float64<u64>> {
        let word = self.operand_word(stage, operand)?;
        crate::staged::Float64::checked(Value::from_bits(word))
    }

    #[inline(always)]
    fn prove_number(&mut self, stage: &mut Concrete, register: Register, _miss: ()) -> Option<()> {
        Value::from_bits(self.read(stage, register))
            .as_number()
            .map(|_| ())
    }

    #[inline(always)]
    fn int_result(&mut self, _stage: &mut Concrete, word: u64) -> u64 {
        Value::integer(word as u32 as i32).to_bits()
    }

    #[inline(always)]
    fn miss(&self) {}

    #[inline(always)]
    fn int_fact(&self) -> InterpreterFact {
        InterpreterFact::Value
    }

    /// The interpreter's registers hold tagged words, so a Number is defined as its boxed word.
    #[inline(always)]
    fn tagged_number_fact(&self) -> Option<InterpreterFact> {
        Some(InterpreterFact::Value)
    }

    #[inline(always)]
    fn number_fact(&self) -> InterpreterFact {
        InterpreterFact::Double
    }

    /// The interpreter takes the VM's general operator in place: a Number row its words leave is the VM's.
    #[inline(always)]
    fn general_operators(&self) -> bool {
        true
    }

    /// The interpreter takes the VM's named and keyed stores in place, where a store row's plan leaves them.
    #[inline(always)]
    fn general_stores(&self) -> bool {
        true
    }

    /// The interpreter takes the VM's named and indexed reads in place, where a read row's plan leaves them.
    #[inline(always)]
    fn general_loads(&self) -> bool {
        true
    }

    /// The local `local` takes `word` as `fact` boxes it: an int32 word as its value, a binary64 word as a Number.
    #[inline(always)]
    fn store_numeric_local(
        &mut self,
        _stage: &mut Concrete,
        local: Register,
        word: u64,
        fact: InterpreterFact,
    ) -> bool {
        if usize::from(local) >= self.locals_len {
            return false;
        }
        let value = match fact {
            InterpreterFact::Value => Value::from_bits(word),
            InterpreterFact::Double => Value::number(f64::from_bits(word)),
        };
        // SAFETY: `local` is inside the frame's local slots.
        unsafe { *self.locals.add(usize::from(local)) = value };
        true
    }
}
