//! The names, environment, global and host-step callouts of `TestFrame` (on when `names` is set and
//! they answer), and its Number, allocation and operator callouts.

use quench_edge::{Held, Pinned};
use super::*;
use crate::bytecode::Atom;
use crate::staged::{Allocation, EdgeEvent, FactEdge, Float64, Int32, Strictness};

/// The `window` size an allocation reads from its registers, as the allocation test counts them.
pub(super) fn window_values(allocation: Allocation) -> i32 {
    match allocation {
        Allocation::ObjectLiteral { window, .. } | Allocation::Concat { window } => {
            i32::from(window.count)
        }
        Allocation::ObjectPair { .. } => 2,
        Allocation::RegExp {
            callee: Some(_), ..
        } => 1,
        Allocation::ArrayOf { elements, .. } => elements.registers().len() as i32,
        Allocation::Empty
        | Allocation::Array { .. }
        | Allocation::RegExp { .. }
        | Allocation::ConstArray { .. }
        | Allocation::Closure { .. }
        | Allocation::Template { .. } => 0,
    }
}

impl<'p, F: Copy> TestFrame<'p, F> {
    /// The fact and the word a callout answers with: the `9` every host-step answer returns.
    fn nine(&self) -> (u64, F) {
        (Value::number(9.0).to_bits(), self.hooks.fact)
    }

    /// The word and fact of the Number operand `operand`, for a `Words` frame.
    fn number_word(&self, operand: Operand) -> Option<(F, u64)> {
        let index = usize::from(operand.register_index()?);
        Some((self.facts[index], self.registers[index]))
    }

    /// The proof `NumberProof::Always` gives: the binary64 word a `Words` frame reads the register as,
    /// which the edge checks. A frame without Number words has none to prove, and declines.
    fn asserted_number(&self, register: Register) -> Option<quench_edge::Value<quench_edge::Number>> {
        let Numbers::Words(words) = &self.hooks.numbers else {
            return None;
        };
        let (fact, word) = self.number_word(Operand::register(register))?;
        let bits = (words.number)(fact, word);
        quench_edge::Value::<quench_edge::Number>::prove(Value::from_bits(bits).edge())
    }

    /// The int32 word of `operand`: its ToInt32, for a comparison that reads it so.
    fn to_int32_word(&self, operand: Operand) -> Option<u64> {
        let number = Value::from_bits(self.operand_word(operand)?).as_number()?;
        Some(u64::from(crate::value::number_to_u32(number)))
    }
}

impl<'p, F: Copy, A: Copy> GlobalFrame<Concrete<A>> for TestFrame<'p, F> {
    fn global_binding(&mut self, _proof: &()) -> GlobalBinding {
        if !self.hooks.names {
            return GlobalBinding::Dynamic;
        }
        match (self.hooks.immutable, self.hooks.held) {
            (Some(value), _) => GlobalBinding::Constant(value),
            (None, Some(value)) => GlobalBinding::Held {
                value,
                ty: Type::ANY,
            },
            (None, None) => GlobalBinding::Dynamic,
        }
    }

    fn global_held(
        &mut self,
        _stage: &mut Concrete<A>,
        destination: Register,
        value: Value,
        _ty: Type,
    ) -> Option<()> {
        if !self.hooks.names {
            return None;
        }
        self.put(destination, value.to_bits());
        Some(())
    }

    fn global_read(
        &mut self,
        _stage: &mut Concrete<A>,
        destination: Register,
        _atom: Atom,
        _site: u16,
        _ty: Type,
        _proof: (),
    ) -> Option<()> {
        if !self.hooks.names {
            return None;
        }
        let value = self.hooks.global_value?;
        self.put(destination, value.to_bits());
        Some(())
    }

    fn global_constant(
        &mut self,
        _stage: &mut Concrete<A>,
        destination: Register,
        value: Value,
    ) -> Option<()> {
        if !self.hooks.names {
            return None;
        }
        self.put(destination, value.to_bits());
        Some(())
    }

    fn global_write(
        &mut self,
        _stage: &mut Concrete<A>,
        _source: Register,
        site: u16,
        value: u64,
        initialize: bool,
    ) -> Option<()> {
        if !self.live() {
            return None;
        }
        self.global_writes.push((site, value, initialize));
        Some(())
    }

    fn global_typeof(
        &mut self,
        _stage: &mut Concrete<A>,
        destination: Register,
        _atom: Atom,
        _site: u16,
    ) -> Option<()> {
        if !self.live() {
            return None;
        }
        self.put(destination, Value::number(1.0).to_bits());
        Some(())
    }
}

impl<'p, F: Copy, A: Copy> EnvironmentFrame<Concrete<A>> for TestFrame<'p, F> {
    fn environment(&mut self, _stage: &mut Concrete<A>) -> Option<(u64, F)> {
        if !self.hooks.names {
            return None;
        }
        self.hooks.storage.map(|storage| (storage, self.hooks.fact))
    }

    fn environment_write(
        &mut self,
        _stage: &mut Concrete<A>,
        slot: u16,
        value: u64,
        _initialize: bool,
    ) -> Option<()> {
        if !self.live() {
            return None;
        }
        self.environment_writes.push((slot, value));
        Some(())
    }

    fn arguments_length(&mut self, _stage: &mut Concrete<A>, slot: u16) -> Option<(u64, F)> {
        (self.live() && slot == 1).then(|| (Value::integer(3).to_bits(), self.hooks.fact))
    }
}

impl<'p, F: Copy, A: Copy> HostStepFrame<Concrete<A>> for TestFrame<'p, F> {
    fn protocol(
        &mut self,
        _stage: &mut Concrete<A>,
        step: Protocol,
        operands: [Option<Register>; 2],
    ) -> Option<(u64, F)> {
        if !self.live() {
            return None;
        }
        self.protocols.push((step, operands));
        Some(self.nine())
    }

    fn global_name(
        &mut self,
        _stage: &mut Concrete<A>,
        name: GlobalName,
        source: Option<Register>,
    ) -> Option<(u64, F)> {
        if !self.live() {
            return None;
        }
        self.global_names.push((name, source));
        Some(self.nine())
    }

    fn local_step(
        &mut self,
        _stage: &mut Concrete<A>,
        step: LocalStep,
        operand: Option<Register>,
    ) -> Option<(u64, F)> {
        if !self.live() {
            return None;
        }
        self.local_steps.push((step, operand));
        Some(self.nine())
    }

    fn gathered_call(&mut self, _stage: &mut Concrete<A>, call: GatheredCall) -> Option<(u64, F)> {
        if !self.live() {
            return None;
        }
        self.gathered_calls.push(call);
        Some(self.nine())
    }

    fn delete_reference<T: Strictness>(
        &mut self,
        _stage: &mut Concrete<A>,
        base: Register,
        key: Register,
    ) -> Option<(u64, F)> {
        if !self.live() {
            return None;
        }
        self.deletes.push((base, key, T::STRICT));
        Some(self.nine())
    }

    fn for_in_next(&mut self, _stage: &mut Concrete<A>, _state: Register) -> Option<(u64, F)> {
        if !self.live() {
            return None;
        }
        let key = self.hooks.keys.pop().unwrap_or(Value::DELETED.to_bits());
        Some((key, self.hooks.fact))
    }

    fn property_key(&mut self, _stage: &mut Concrete<A>, source: Register) -> Option<(u64, F)> {
        if !self.live() {
            return None;
        }
        self.property_keys.push(source);
        Some(self.nine())
    }
}

impl<'p, F: Copy, A: Copy> ArithFrame<Concrete<A>> for TestFrame<'p, F> {
    type Number = quench_edge::Value<quench_edge::Number>;

    fn general_operators(&self) -> bool {
        self.hooks.general
    }

    fn general_binary(&mut self, _stage: &mut Concrete<A>, binary: GeneralBinary) -> Option<(u64, F)> {
        if !self.live() {
            return None;
        }
        self.binaries.push(binary);
        Some(self.nine())
    }

    fn general_decision(&mut self, _stage: &mut Concrete<A>, binary: GeneralBinary) -> Option<(u64, F)> {
        if !self.hooks.decides {
            return None;
        }
        self.binaries.push(binary);
        self.hooks
            .answer
            .map(|holds| (Value::boolean(holds).to_bits(), self.hooks.fact))
    }

    fn int_operand(&mut self, _stage: &mut Concrete<A>, operand: Operand, _miss: ()) -> Option<Int32<u64>> {
        match self.hooks.numbers {
            Numbers::Words(words) => {
                let (fact, word) = self.number_word(operand)?;
                Some(Int32::by_fact(Held::pinned((words.int)(fact, word), Pinned::int32())))
            }
            Numbers::Checked | Numbers::Raw => {
                let value = Value::from_bits(self.operand_word(operand)?);
                Int32::checked(value, &FactEdge::at(EdgeEvent::Miss))
            }
        }
    }

    fn int32_operand(
        &mut self,
        stage: &mut Concrete<A>,
        operand: Operand,
        miss: (),
    ) -> Option<Int32<u64>> {
        if !self.hooks.to_int32 {
            return self.int_operand(stage, operand, miss);
        }
        let word = self.to_int32_word(operand)?;
        Some(Int32::by_fact(Held::pinned(word, Pinned::int32())))
    }

    fn number_operand(
        &mut self,
        _stage: &mut Concrete<A>,
        operand: Operand,
        _miss: (),
    ) -> Option<Float64<u64>> {
        match self.hooks.numbers {
            Numbers::Words(words) => {
                let (fact, word) = self.number_word(operand)?;
                let bits = (words.number)(fact, word);
                Some(Float64::by_fact(Held::pinned(bits, Pinned::float64())))
            }
            Numbers::Raw => {
                let word = self.operand_word(operand)?;
                Some(Float64::by_fact(Held::pinned(word, Pinned::float64())))
            }
            Numbers::Checked => {
                let value = Value::from_bits(self.operand_word(operand)?);
                Float64::checked(value, &FactEdge::at(EdgeEvent::Miss))
            }
        }
    }

    fn prove_number(
        &mut self,
        _stage: &mut Concrete<A>,
        register: Register,
        _miss: (),
    ) -> Option<quench_edge::Value<quench_edge::Number>> {
        match self.hooks.prove {
            NumberProof::Declines => None,
            NumberProof::Number => {
                let word = Value::from_bits(self.word(register)).edge();
                quench_edge::Value::<quench_edge::Number>::prove(word)
            }
            NumberProof::Always => self.asserted_number(register),
        }
    }

    fn int_result(&mut self, _stage: &mut Concrete<A>, word: u64) -> u64 {
        if self.hooks.boxed_ints {
            Value::integer(word as i32).to_bits()
        } else {
            word
        }
    }

    fn miss(&self) {}

    fn int_fact(&self) -> F {
        self.hooks.int_fact
    }

    fn number_fact(&self) -> F {
        self.hooks.number_fact
    }

    fn tagged_number_fact(&self) -> Option<F> {
        self.hooks.tagged_number_fact
    }

    fn observe_operands(&mut self, _stage: &mut Concrete<A>, pair: [Operand; 2], fact: OperandObservation) {
        self.observed_pairs.push(pair);
        self.observations.push(fact);
    }

    fn stable_prototype(&mut self, _stage: &mut Concrete<A>, _constructor: Register) -> Option<u64> {
        self.hooks.prototype
    }

    fn html_dda_possible(&self) -> bool {
        !self.hooks.no_html_dda
    }
}

impl<'p, F: Copy, A: Copy> AllocationFrame<Concrete<A>> for TestFrame<'p, F> {
    /// A frame with a heap allocates the value `window_values` names: the number of registers the
    /// allocation reads, written to the destination.
    fn allocate_value(
        &mut self,
        _stage: &mut Concrete<A>,
        destination: Register,
        allocation: Allocation,
        _proof: (),
    ) -> Option<u64> {
        self.heap?;
        let value = Value::integer(window_values(allocation)).to_bits();
        self.put(destination, value);
        Some(value)
    }
}

impl<'p, F: Copy> NumericFrame<Concrete<Arenas>> for TestFrame<'p, F> {}
