//! The register answers of a closed frame (`staged::Frame`): registers, constants, truthiness, control, environment,
//! frame locals and allocations.
use super::frame::ClosedFrame;
use quench_runtime::typed_ir::Lattice;
use super::*;
use quench_runtime::staged::optic::Lens;

impl<H: Homes> staged::Frame<Emit<'_, '_>> for ClosedFrame<'_, '_, H> {
    type Fact = Rep;
    type Control = Flow;

    fn fact(&self, register: Register) -> Rep {
        self.homes.fact(register)
    }
    /// A register's type is the representation its fact names: an int32 or a binary64 is a Number.
    fn register_type(&self, register: Register) -> Option<quench_runtime::typed_ir::Type> {
        match self.homes.fact(register) {
            Rep::Int32 => Some(quench_runtime::typed_ir::Type::INT32),
            Rep::Float64 => Some(quench_runtime::typed_ir::Type::NUMBER),
            Rep::Word | Rep::Static | Rep::Optional | Rep::MaybeNumber | Rep::MaybeByte | Rep::Tagged => self.homes.proven_type(register),
            Rep::Byte => None,
        }
    }
    fn read(&mut self, stage: &mut Emit<'_, '_>, register: Register) -> ir::Value {
        self.word(stage, register)
    }
    fn write(&mut self, stage: &mut Emit<'_, '_>, register: Register, word: ir::Value, fact: Rep) {
        self.homes.write(stage.builder, register, word, fact);
    }
    fn move_register(
        &mut self,
        stage: &mut Emit<'_, '_>,
        destination: Register,
        source: Register,
    ) -> ir::Value {
        match self.homes.copy(stage.builder, destination, source) {
            Some(word) => word,
            None => stage.constant(0),
        }
    }
    fn this(&mut self, _stage: &mut Emit<'_, '_>) -> ir::Value {
        unreachable!("a closed register row reads no this")
    }
    /// A closed function's object `this` is the word the caller holds for it: no test.
    fn this_value(&mut self, stage: &mut Emit<'_, '_>) -> Option<(ir::Value, Rep)> {
        if !self.plans.this {
            return None;
        }
        Some((self.homes.this(stage.builder)?, Rep::Word))
    }
    fn define_this(&mut self, _stage: &mut Emit<'_, '_>, _destination: Register, _this: ir::Value) {
        unreachable!("a closed register row reads no this")
    }
    fn constant(
        &mut self,
        stage: &mut Emit<'_, '_>,
        constant: staged::Constant,
    ) -> (ir::Value, Rep) {
        if let Some(index) = constant.string_index() {
            if let Some(address) = self.homes.string_address(stage.builder, index) {
                return (address, Rep::Word);
            }
            self.residue = true;
            return (stage.constant(0), Rep::Static);
        }
        immediate(stage.builder, constant.value).unwrap_or_else(|| {
            self.residue = true;
            (stage.constant(0), Rep::Static)
        })
    }
    /// A boolean's truthiness is its byte; a word's (an object's address, 0 for `null`) and an int32's whether it is
    /// not 0; a binary64's whether it is neither 0 nor NaN (`number_machine::number_truthy`); a value the build holds
    /// whole has no word here.
    fn truthiness(&mut self, stage: &mut Emit<'_, '_>, register: Register) -> Option<ir::Value> {
        let operand = self.operand(stage, Operand::register(register))?;
        if operand.1 == Rep::Word {
            let ty = self.homes.proven_type(register)?;
            return Some(staged::closed_words::truth(stage, operand.0, text_word(ty)));
        }
        // A boolean's byte; a word's (an object's address, 0 for `null`) and an int32's whether it is not 0; a
        // binary64's whether it is neither 0 nor NaN, which a Number-or-undefined binary64 shares (`undefined`'s bits
        // are a NaN); a value the build holds whole has no word here.
        match operand {
            (word, Rep::Byte) => Some(word),
            // A boolean-or-absent word is true only as `true`'s runtime bits (`ClosedRep::true_word`).
            (word, Rep::MaybeByte) => Some(stage.eq_imm(word, Rep::true_word())),
            (word, Rep::Word | Rep::Int32) => Some(stage.ne_imm(word, 0u64)),
            // An absent int32's word has a low half of 0 (`ValueLayout::ABSENT_INT32`), so the low half decides.
            (word, Rep::Optional) => Some(staged::closed_numbers::optional_truthy(stage.machine(), word)),
            (number, Rep::Float64 | Rep::MaybeNumber) => {
                Some(quench_runtime::staged::number_machine::number_truthy(stage, number))
            }
            (word, Rep::Tagged) => Some(super::tagged::truthy(stage, word)),
            (_, Rep::Static) => None,
        }
    }
    fn truthiness_under(
        &mut self,
        stage: &mut Emit<'_, '_>,
        register: Register,
        rule: staged::TruthRule,
    ) -> Option<ir::Value> {
        if rule == staged::TruthRule::Coercive {
            return self.truthiness(stage, register);
        }
        let ty = self.homes.proven_type(register)?;
        let falsy = Type::NULLISH.join(Type::language(quench_runtime::ValueType::Boolean));
        if ty.is_subtype(falsy.complement_languages()) {
            return Some(closed_code::constant(stage.builder, ir::types::I8, 1));
        }
        match self.operand(stage, Operand::register(register))? {
            (word, Rep::Word) => Some(staged::closed_words::truth(stage, word, false)),
            (word, Rep::Byte) => Some(word),
            (word, Rep::MaybeByte) => Some(stage.eq_imm(word, Rep::true_word())),
            (word, Rep::Optional) => Some(closed_code::optional_present(stage.builder, word)),
            (word, Rep::MaybeNumber) => Some(closed_code::maybe_present(stage.builder, word)),
            (word, Rep::Tagged) => Some(super::tagged::truthy(stage, word)),
            _ => None,
        }
    }
    fn branch(&mut self, _stage: &mut Emit<'_, '_>, condition: ir::Value) -> Flow {
        Flow::Branch(condition)
    }
    fn jump(&mut self, _stage: &mut Emit<'_, '_>) -> Flow {
        Flow::Jump
    }
    fn branch_table(
        &mut self,
        _stage: &mut Emit<'_, '_>,
        index: ir::Value,
        entries: u32,
    ) -> Option<Flow> {
        Some(Flow::Table(index, entries))
    }
    fn boolean(&mut self, _stage: &mut Emit<'_, '_>, condition: ir::Value) -> (ir::Value, Rep) {
        (condition, Rep::Byte)
    }
    fn ret(&mut self, _stage: &mut Emit<'_, '_>, register: Register) -> Option<Flow> {
        Some(Flow::Return(register))
    }
    /// A closed function's throw completes the frame with the value, which the caller raises (`Flow::Raise`).
    fn raise(&mut self, _stage: &mut Emit<'_, '_>, source: Register) -> Option<Flow> {
        Some(Flow::Raise(source))
    }
    /// A loop whose iterator closes on its own path keeps its cleanup entry as the caller's fact (`ClosedPlans::cleanup`).
    fn iterator_push(
        &mut self,
        _stage: &mut Emit<'_, '_>,
        _iterator: Register,
        _done: Register,
    ) -> Option<()> {
        self.plans.cleanup.then_some(())
    }
    fn iterator_pop(&mut self, _stage: &mut Emit<'_, '_>) -> Option<()> {
        self.plans.cleanup.then_some(())
    }
    /// A capture is its environment slot (`ClosedPlans::slot`); a root binding is no closed function's.
    fn capture_slot(
        &mut self,
        stage: &mut Emit<'_, '_>,
        _depth: u16,
        _slot: u16,
        root: bool,
    ) -> Option<(ir::Value, Rep)> {
        if root {
            return None;
        }
        self.slot_read(stage)
    }
    fn store_capture(
        &mut self,
        stage: &mut Emit<'_, '_>,
        _depth: u16,
        _slot: u16,
        value: ir::Value,
        fact: Rep,
    ) -> Option<()> {
        self.slot_write(stage, value, fact)
    }
    /// A frame local is the caller's frame slot (`Homes::local_load`), as an environment local is.
    fn load_local(
        &mut self,
        stage: &mut Emit<'_, '_>,
        slot: u16,
        _miss: Option<ir::Block>,
    ) -> Option<(ir::Value, Rep)> {
        if !self.plans.environment {
            return None;
        }
        self.homes.local_load(stage.builder, slot)
    }
    fn store_local(
        &mut self,
        stage: &mut Emit<'_, '_>,
        slot: u16,
        value: ir::Value,
        _miss: Option<ir::Block>,
    ) -> bool {
        self.plans.environment
            && self
                .homes
                .local_define(stage.builder, slot, value)
                .is_some()
    }
    /// A copy into a frame local keeps the register's every fact, a value the build holds whole included.
    fn copy_to_local(
        &mut self,
        stage: &mut Emit<'_, '_>,
        slot: u16,
        source: Register,
        _miss: Option<ir::Block>,
    ) -> Option<ir::Value> {
        if !self.plans.environment {
            return None;
        }
        self.homes.local_store(stage.builder, slot, source)
    }
}

impl<H: Homes> quench_runtime::staged::HostStepFrame<Emit<'_, '_>> for ClosedFrame<'_, '_, H> {
    /// There is no VM: an environment local's load is the caller's frame slot (`ClosedPlans::environment`).
    fn local_step(
        &mut self,
        stage: &mut Emit<'_, '_>,
        step: staged::LocalStep,
        _operand: Option<Register>,
    ) -> Option<(ir::Value, Rep)> {
        match step {
            staged::LocalStep::Load { .. } if self.plans.slot.is_some() => self.slot_read(stage),
            staged::LocalStep::Load { slot } if self.plans.environment => {
                self.homes.local_load(stage.builder, slot)
            }
            _ => self.host_word(stage),
        }
    }
    /// The step the caller made at the program's edge (`ClosedPlans::host`).
    fn protocol(
        &mut self,
        stage: &mut Emit<'_, '_>,
        _step: staged::Protocol,
        _operands: [Option<Register>; 2],
    ) -> Option<(ir::Value, Rep)> {
        self.host_word(stage)
    }
    /// The read the caller made at the program's edge (`ClosedPlans::host`).
    fn enumerated_get(
        &mut self,
        stage: &mut Emit<'_, '_>,
        _base: Register,
        _key: Register,
    ) -> Option<(ir::Value, Rep)> {
        self.host_word(stage)
    }
    /// The deletion the caller made at the program's edge (`ClosedPlans::host`).
    fn delete_reference<T: quench_runtime::staged::Strictness>(
        &mut self,
        stage: &mut Emit<'_, '_>,
        _base: Register,
        _key: Register,
    ) -> Option<(ir::Value, Rep)> {
        self.host_word(stage)
    }
    /// The call the caller made at the program's edge (`ClosedPlans::host`).
    fn gathered_call(
        &mut self,
        stage: &mut Emit<'_, '_>,
        _call: staged::GatheredCall,
    ) -> Option<(ir::Value, Rep)> {
        self.host_word(stage)
    }
    /// The name step the caller made at the program's edge (`ClosedPlans::host`).
    fn global_name(
        &mut self,
        stage: &mut Emit<'_, '_>,
        _name: staged::GlobalName,
        _source: Option<Register>,
    ) -> Option<(ir::Value, Rep)> {
        self.host_word(stage)
    }
    /// The key the caller stepped at the program's edge (`ClosedPlans::host`).
    fn for_in_next(
        &mut self,
        stage: &mut Emit<'_, '_>,
        _state: Register,
    ) -> Option<(ir::Value, Rep)> {
        self.host_word(stage)
    }
    /// The key the caller converted at the program's edge (`ClosedPlans::host`).
    fn property_key(
        &mut self,
        stage: &mut Emit<'_, '_>,
        _source: Register,
    ) -> Option<(ir::Value, Rep)> {
        self.host_word(stage)
    }
    /// The call of a host edge by the caller's emitter (`ClosedFrame::edge_call`).
    fn host_edge(
        &mut self,
        stage: &mut Emit<'_, '_>,
        edge: quench_facts::host_edges::HostEdge,
        args: &[ir::Value],
    ) -> Option<(ir::Value, Rep)> {
        self.edge_call(stage, edge, args)
    }
}

impl<H: Homes> staged::EnvironmentFrame<Emit<'_, '_>> for ClosedFrame<'_, '_, H> {
    fn environment_copy(
        &mut self,
        stage: &mut Emit<'_, '_>,
        slot: u16,
        source: Register,
    ) -> Option<()> {
        // A slot every store fills with a value the build holds whole keeps no word: nothing to read or write.
        if let Some(SlotAt::Known) = self.plans.slot {
            return Some(());
        }
        if self.plans.slot.is_some() {
            let (value, from) = self.word_rep(stage, source);
            return self.slot_write(stage, value, from);
        }
        if !self.plans.environment {
            return None;
        }
        self.homes
            .local_store(stage.builder, slot, source)
            .map(|_| ())
    }
}

impl<H: Homes> staged::AllocationFrame<Emit<'_, '_>> for ClosedFrame<'_, '_, H> {
    fn activation_bytes(
        &mut self,
        stage: &mut Emit<'_, '_>,
        _proof: staged::lifetime::Region,
        bytes: u32,
    ) -> Option<ir::Value> {
        let slot = self.homes.locals()?.backings.reserve(stage.builder, bytes).ok()?;
        Some(staged::emitted_words::slot_address(stage.machine(), slot, 0))
    }

    /// A literal's record is the word the caller placed it at (`ClosedPlans::allocated`). A populated record literal then
    /// stores each of its fields into that word at the field's sealed place (`ClosedPlans::literal`), in key order.
    fn allocate_value(
        &mut self,
        stage: &mut Emit<'_, '_>,
        destination: Register,
        _allocation: staged::Allocation,
        _proof: EmitProof,
    ) -> Option<ir::Value> {
        let word = self.plans.allocated?.word();
        self.homes
            .write(stage.builder, destination, word, Rep::Word);
        let miss = self.miss;
        for index in 0..self.plans.literal.len() {
            let field = self.plans.literal[index];
            let proof = self.plans.proofs.mint(field.proof);
            staged::property_write::literal_field(
                stage,
                self,
                (destination, field.register),
                (field.place, proof),
                miss,
            )?;
        }
        Some(word)
    }

    /// An element definition is one store at its sealed place (`ClosedPlans::element_write`), and the
    /// caller's variable for it where it keeps one.
    fn define_element(
        &mut self,
        stage: &mut Emit<'_, '_>,
        array: ir::Value,
        _index: u32,
        value: ir::Value,
    ) -> Option<()> {
        let write = self.plans.element_write?;
        let value = if write.widen {
            widened(stage, value, write.place.held)
        } else {
            value
        };
        let proof = self.plans.proofs.mint(write.store);
        let stored = quench_facts::held::StoredValue::with(value, proof);
        let word = stored.word();
        write.place.element_lens().put(stage, array, stored);
        if let Some(kept) = write.kept {
            stage.builder.def_var(kept, word)
        }
        Some(())
    }
}
