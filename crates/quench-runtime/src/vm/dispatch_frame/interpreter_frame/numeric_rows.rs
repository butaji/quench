use super::*;
use crate::staged::Arenas;
use quench_facts::fact_edge::{EdgeEvent, FactEdge};
use crate::bytecode::FieldLookup;
use crate::staged::{
    ArithFrame, ElementFrame, GeneralBinary, KeyedStore, NamedStore,
    NumericFrame,
};

impl ArithFrame<Concrete<Arenas>> for InterpreterFrame<'_> {
    type Number = quench_edge::Value<quench_edge::Number>;

    /// The VM's unary operator of the register `source` at the frame's site. A raise is stashed for the runner.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn general_unary(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        operator: u32,
        source: Register,
    ) -> Option<(u64, InterpreterFact)> {
        let (program, owner) = (self.program, self.site.owner);
        let vm = self.vm();
        let operand = vm.owner_register(owner, source);
        let result = vm.unary(program, operator, operand);
        crate::vm::call_out::stash_value(&mut self.raised, result, InterpreterFact::Value)
    }

    /// The VM's binary operator at the frame's site, its operands read there. A raise is stashed for the runner.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn general_binary(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        binary: GeneralBinary,
    ) -> Option<(u64, InterpreterFact)> {
        let (program, owner) = (self.program, self.site.owner);
        let result = self.vm().general_binary(program, owner, binary);
        crate::vm::call_out::stash_value(&mut self.raised, result, InterpreterFact::Value)
    }

    /// The truth of the VM's binary operator at the frame's site, its operands read there. A raise is stashed for
    /// the runner.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn general_decision(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        binary: GeneralBinary,
    ) -> Option<(u64, InterpreterFact)> {
        let (program, owner) = (self.program, self.site.owner);
        let result = self.vm().general_decision(program, owner, binary);
        crate::vm::call_out::stash_truth(&mut self.raised, result, InterpreterFact::Value)
    }

    /// The VM's numeric update of the register `source` at the frame's site. A raise is stashed for the runner.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn general_update(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        update: crate::staged::NumericUpdate,
        source: Register,
    ) -> Option<(u64, InterpreterFact)> {
        let (program, owner) = (self.program, self.site.owner);
        let vm = self.vm();
        let operand = vm.owner_register(owner, source);
        let result = vm.numeric_update_of(program, update, operand);
        crate::vm::call_out::stash_value(&mut self.raised, result, InterpreterFact::Value)
    }

    /// An int32 operand's word, from its register's tagged word.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn int_operand(
        &mut self,
        stage: &mut Concrete<Arenas>,
        operand: Operand,
        _miss: (),
    ) -> Option<crate::staged::Int32<u64>> {
        let word = self.operand_word(stage, operand)?;
        crate::staged::Int32::checked(Value::from_bits(word), &FactEdge::at(EdgeEvent::Miss))
    }

    #[inline]
    fn available_int(
        &mut self,
        stage: &mut Concrete<Arenas>,
        operand: Operand,
    ) -> Option<crate::staged::Int32<u64>> {
        self.int_operand(stage, operand, ())
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn number_operand(
        &mut self,
        stage: &mut Concrete<Arenas>,
        operand: Operand,
        _miss: (),
    ) -> Option<crate::staged::Float64<u64>> {
        let word = self.operand_word(stage, operand)?;
        crate::staged::Float64::checked(Value::from_bits(word), &FactEdge::at(EdgeEvent::Miss))
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn prove_number(
        &mut self,
        stage: &mut Concrete<Arenas>,
        register: Register,
        _miss: (),
    ) -> Option<quench_edge::Value<quench_edge::Number>> {
        let word = self.read(stage, register);
        quench_edge::Value::<quench_edge::Number>::prove(Value::from_bits(word).edge())
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn int_result(&mut self, _stage: &mut Concrete<Arenas>, word: u64) -> u64 {
        Value::integer(word as u32 as i32).to_bits()
    }

    #[inline]
    fn miss(&self) {}

    #[inline]
    fn int_fact(&self) -> InterpreterFact {
        InterpreterFact::Value
    }

    /// The interpreter's registers hold tagged words, so a Number is defined as its boxed word.
    #[inline]
    fn tagged_number_fact(&self) -> Option<InterpreterFact> {
        Some(InterpreterFact::Value)
    }

    #[inline]
    fn number_fact(&self) -> InterpreterFact {
        InterpreterFact::Double
    }

    /// The interpreter takes the VM's general operator in place: a Number row its words leave is the VM's.
    #[inline]
    fn general_operators(&self) -> bool {
        true
    }

    /// The local `local` takes `word` as `fact` boxes it: an int32 word as its value, a binary64 word as a Number.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn store_numeric_local(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        local: Register,
        word: u64,
        fact: InterpreterFact,
    ) -> bool {
        if local.index() >= self.locals_len {
            return false;
        }
        let value = fact.tag(word);
        // SAFETY: `local` is inside the frame's local slots.
        unsafe { *self.locals.add(local.index()) = value };
        true
    }
}

impl ElementFrame<Concrete<Arenas>> for InterpreterFrame<'_> {
    /// The interpreter takes the VM's named and keyed stores in place, where a store row's plan leaves them.
    #[inline]
    fn general_stores(&self) -> bool {
        true
    }

    /// The interpreter takes the VM's named and indexed reads in place, where a read row's plan leaves them.
    #[inline]
    fn general_loads(&self) -> bool {
        true
    }

    /// The VM's indexed read at the frame's site, a symbol key's getter in place as `field_load`'s.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn element_load(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        [base, key]: [Operand; 2],
        destination: Register,
    ) -> Option<(u64, InterpreterFact)> {
        self.load_element_row(base, key, Some(destination))
    }

    /// The VM's keyed store at the frame's site. A raise is stashed for the runner.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn element_store(&mut self, _stage: &mut Concrete<Arenas>, store: KeyedStore) -> Option<u64> {
        let (program, site) = (self.program, self.site);
        let stored = self.vm().keyed_store(program, site, store);
        crate::vm::call_out::stash_raise(&mut self.raised, stored).map(|()| 0)
    }
}

impl NumericFrame<Concrete<Arenas>> for InterpreterFrame<'_> {
    /// The VM's named read at the frame's site, a getter running in place where the frame allows it.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn field_load(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        lookup: FieldLookup,
        destination: Register,
    ) -> Option<(u64, InterpreterFact)> {
        self.load_field_row(lookup, Some(destination))
    }

    /// The VM's named store at the frame's site. A raise is stashed for the runner.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn field_store(&mut self, _stage: &mut Concrete<Arenas>, store: NamedStore) -> Option<u64> {
        let (program, site) = (self.program, self.site);
        let stored = self.vm().named_store(program, site, store);
        crate::vm::call_out::stash_raise(&mut self.raised, stored).map(|()| 0)
    }
}
