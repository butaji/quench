//! The heap answers of a closed frame: indexed element reads and stores (`ElementFrame`) and property reads (`PropertyFrame`).
use super::frame::ClosedFrame;
use super::*;
use quench_runtime::staged::optic::Lens;

/// The element of a planned read at an int32 key that is in its bounds or absent. A fixed literal's word is read at
/// the clamped `index` (0 where absent, so the load stays in the array) and selected; a growing array's is read in
/// the branch `present` takes, so its load runs only on the in-range path.
fn optional_element(
    stage: &mut Emit<'_, '_>,
    array: ir::Value,
    (element, index): (staged::sealed::Place, ir::Value),
    (present, absent): (ir::Value, Absent),
    through: Option<ir::Value>,
) -> ir::Value {
    let Some(values) = through else {
        let address = staged::sealed::element(stage, array, index);
        let word = element.element_lens().get(stage, address);
        let word = held_as_absent(stage, word, element, absent);
        let absent = absent.materialize(stage.builder);
        return stage.select(present, word, absent);
    };
    element_or_absent(stage, present, absent, |stage| {
        let address = staged::sealed::element(stage, values, index);
        let word = element.element_lens().get(stage, address);
        held_as_absent(stage, word, element, absent)
    })
}
/// An element `word` in the type of the hole `absent` it meets: an int32 element read as int32-or-absent is its
/// sign-extended word (`ValueLayout::ABSENT_INT32`'s encoding); a boolean element read as boolean-or-absent is its
/// boolean word (`representation::boolean_of_byte`); any other element already has the hole's type.
fn held_as_absent(stage: &mut Emit<'_, '_>, word: ir::Value, element: staged::sealed::Place, absent: Absent) -> ir::Value {
    let int32 = stage.builder.func().dfg.value_type(word) == ir::types::I32;
    if int32 && absent.ty() == ir::types::I64 {
        return closed_code::sign_extended(stage.builder, word);
    }
    if absent.ty() == ir::types::I64 && element.held == staged::sealed::Held::Byte {
        return super::representation::boolean_of_byte(stage.builder, word);
    }
    word
}
/// The word a planned read takes where `present` holds, else `absent`: one branch on `present`, the element loaded
/// on its own block and the hole built on another, the two words meeting at a parameter of the join.
fn element_or_absent(
    stage: &mut Emit<'_, '_>,
    present: ir::Value,
    absent: Absent,
    load: impl FnOnce(&mut Emit<'_, '_>) -> ir::Value,
) -> ir::Value {
    let loaded = stage.builder.create_block();
    let missing = closed_code::cold_block(stage.builder);
    let join = stage.builder.create_block();
    let word = stage.builder.append_block_param(join, absent.ty());
    quench_runtime::staged::emitted_words::branch_if(stage.machine(), present, (loaded, &[]), (missing, &[]));
    stage.builder.switch_to_block(loaded);
    stage.builder.seal_block(loaded);
    let element = load(stage);
    quench_runtime::staged::emitted_words::goto(stage.machine(), join, &[element]);
    stage.builder.switch_to_block(missing);
    stage.builder.seal_block(missing);
    let hole = absent.materialize(stage.builder);
    quench_runtime::staged::emitted_words::goto(stage.machine(), join, &[hole]);
    stage.builder.switch_to_block(join);
    stage.builder.seal_block(join);
    word
}
impl<H: Homes> staged::ElementFrame<Emit<'_, '_>> for ClosedFrame<'_, '_, H> {
    /// An element of a closed array literal is where its plan says (`ClosedPlans::element_read`): no view, no guard.
    fn planned_element(
        &mut self,
        stage: &mut Emit<'_, '_>,
        base: Register,
        key: Operand,
    ) -> Option<ir::Value> {
        if let Some((access, slot)) = self.plans.local_element {
            return self.local_read(stage, access, slot, key);
        }
        match self.plans.element_read? {
            ElementAt::Known(word, _) => Some(word),
            ElementAt::Sealed(place) => self.sealed_read(stage, base, place),
            ElementAt::Indexed(place) => self.indexed_read(stage, base, key, place),
            ElementAt::Offset {
                element,
                key,
                through,
            } => self.offset_read(stage, base, element, key, through),
            ElementAt::Stepped { step, element } => self.stepped_read(stage, step, element),
            ElementAt::Optional {
                element,
                index,
                present,
                absent,
                through,
            } => {
                let array = self.word(stage, base);
                Some(optional_element(
                    stage,
                    array,
                    (element, index),
                    (present, absent),
                    through,
                ))
            }
            ElementAt::Through { values, element } => self.keyed_read(stage, values, key, element),
        }
    }
    /// The atom the caller proved the key names (`ClosedPlans::named`).
    fn named_key(&self, _key: Operand) -> Option<quench_runtime::bytecode::Atom> {
        self.plans.named
    }
    /// A store into a closed array literal is one write where its plan says (`ClosedPlans::element_store`): the
    /// key's fact bounds it into the literal, so no view, no bound test, no barrier (the arena holds no counts). A
    /// growing array's store writes in place here where its key lies within the length (`growth_within`).
    fn planned_element_store(
        &mut self,
        stage: &mut Emit<'_, '_>,
        base: Register,
        key: Register,
        value: Register,
    ) -> Option<ir::Value> {
        if let Some((access, slot)) = self.plans.local_element {
            let values = staged::emitted_words::slot_address(stage.machine(), slot, access.offset());
            let view = access.view(stage, values);
            return staged::element_rows::write_typed(stage, self, view, (value, key));
        }
        self.literal_store(stage, base, key, value)
    }
    /// Whether the key of a growing array's store lies within its length: the test the shared row branches on, from
    /// the plan's growth fact (`ElementStore::grow`). A store the plan steps (`StepAt`) grows nothing.
    fn growth_within(&self, stage: &mut Emit<'_, '_>) -> Option<ir::Value> {
        if self.plans.local_element.is_some() {
            return None;
        }
        let store = self.plans.element_store?;
        let grow = store.grow.filter(|_| store.step.is_none())?;
        Some(staged::closed_access::wide_in_bounds(stage.builder, grow.key, grow.length))
    }
    /// A growing array's store past its length (`growth_within` does not hold): the growth edge makes room and
    /// writes the element (`grow_element`); the stored word.
    fn grow_store(&mut self, stage: &mut Emit<'_, '_>, value: Register) -> Option<ir::Value> {
        let store = self.plans.element_store?;
        let grow = store.grow?;
        let word = self.element_value(stage, store, value)?.word();
        grow_element(stage, self.homes, grow, store.place, word);
        Some(word)
    }
}

impl<H: Homes> ClosedFrame<'_, '_, H> {
    /// The word `value` stores into `store`'s element: converted to the element's representation, and held under the
    /// proof the store's ticket gives.
    fn element_value(
        &mut self,
        stage: &mut Emit<'_, '_>,
        store: ElementStore,
        value: Register,
    ) -> Option<quench_facts::held::StoredValue<ir::Value>> {
        let (word, rep) = self.operand(stage, Operand::register(value))?;
        let word = match (rep, store.place.held) {
            // An int32-or-absent value in a binary64 element is the Number it reads as.
            (Rep::Optional, staged::sealed::Held::Float64) => {
                closed_code::optional_as_number(stage.builder, word)
            }
            _ if store.widen => widened(stage, word, store.place.held),
            _ => word,
        };
        let proof = self.plans.proofs.mint(store.store);
        Some(quench_facts::held::StoredValue::with(word, proof))
    }
    /// The in-place store of a literal (`planned_element_store`): the element at the key among the growing array's
    /// values (`through`, else the growing array's register) or the literal's own words, after any stepped address.
    fn literal_store(
        &mut self,
        stage: &mut Emit<'_, '_>,
        base: Register,
        key: Register,
        value: Register,
    ) -> Option<ir::Value> {
        let store = self.plans.element_store?;
        let array = self.word(stage, base);
        let stored = self.element_value(stage, store, value)?;
        let word = stored.word();
        if let Some(step) = store.step {
            return self.stepped_store(stage, step, store.place, stored);
        }
        let index = match store.grow {
            Some(grow) => staged::emitted_words::narrow(stage.builder, grow.key),
            None => {
                let (index, Rep::Int32) = self.operand(stage, Operand::register(key))? else {
                    return None;
                };
                index
            }
        };
        let elements = match store.through.or_else(|| store.grow.map(|grow| grow.register)) {
            Some(register) => self.homes.grown_values(stage.builder, register),
            None => array,
        };
        write_element(stage, elements, index, store.place, stored);
        Some(word)
    }
}

/// The write of `value` at `index` among `elements`: the element's place, past the word the key indexes.
fn write_element(
    stage: &mut Emit<'_, '_>,
    elements: ir::Value,
    index: ir::Value,
    place: staged::sealed::Place,
    value: quench_facts::held::StoredValue<ir::Value>,
) {
    let address = staged::sealed::element(stage, elements, index);
    place.element_lens().put(stage, address, value);
}

impl<H: Homes> ClosedFrame<'_, '_, H> {
    /// The element of the literal at `base` that `place` names (`ElementAt::Sealed`).
    fn sealed_read(
        &mut self,
        stage: &mut Emit<'_, '_>,
        base: Register,
        place: staged::sealed::Place,
    ) -> Option<ir::Value> {
        let array = self.word(stage, base);
        Some(place.element_lens().get(stage, array))
    }
    /// The element of the literal at `base` at the key `key` reads (`ElementAt::Indexed`).
    fn indexed_read(
        &mut self,
        stage: &mut Emit<'_, '_>,
        base: Register,
        key: Operand,
        place: staged::sealed::Place,
    ) -> Option<ir::Value> {
        let array = self.word(stage, base);
        self.keyed_read(stage, array, key, place)
    }
    /// The element at the key register `key` plus a constant (`ElementAt::Offset`): among the growing array's values
    /// `through` holds, else among the literal's own words at `base`.
    fn offset_read(
        &mut self,
        stage: &mut Emit<'_, '_>,
        base: Register,
        element: staged::sealed::Place,
        key: Register,
        through: Option<ir::Value>,
    ) -> Option<ir::Value> {
        let array = match through {
            Some(values) => values,
            None => self.word(stage, base),
        };
        self.keyed_read(stage, array, Operand::register(key), element)
    }
    /// The element a covered access of a fast loop copy reads (`ElementAt::Stepped`): at its stepped address, which the
    /// counter register's int32 scales, `element` past it.
    fn stepped_read(
        &mut self,
        stage: &mut Emit<'_, '_>,
        step: StepAt,
        element: staged::sealed::Place,
    ) -> Option<ir::Value> {
        let address = self.stepped_address(stage, step)?;
        Some(element.element_lens().get(stage, address))
    }
}

impl<'p, H: Homes> staged::PropertyFrame<Emit<'_, '_>> for ClosedFrame<'_, 'p, H> {
    type Plans = &'p ClosedPlans;
    fn plans(&self) -> &'p ClosedPlans {
        self.plans
    }
    /// A closed function's `this` is bound by its Static fact: no test.
    fn field_this(&mut self, stage: &mut Emit<'_, '_>, _miss: ir::Block) -> Option<ir::Value> {
        self.homes.this(stage.builder)
    }
    /// A read whose value the caller already holds (`FieldAt::Known`) answers before the row reads its base,
    /// which may hold no word (a host object the build knows).
    fn hoisted(
        &mut self,
        stage: &mut Emit<'_, '_>,
        _lookup: quench_runtime::bytecode::FieldLookup,
    ) -> Option<ir::Value> {
        match self.plans.field? {
            FieldAt::Known(_) => self.known_value(stage, staged::property::Owner::Temporary),
            FieldAt::Sealed(_) => None,
        }
    }
    fn known_value(
        &mut self,
        stage: &mut Emit<'_, '_>,
        _owner: staged::property::Owner,
    ) -> Option<ir::Value> {
        match self.plans.field? {
            FieldAt::Known(Some((word, _))) => Some(word),
            FieldAt::Known(None) => Some(stage.constant(0)),
            FieldAt::Sealed(_) => None,
        }
    }
    /// A local base (a local read fused into the lookup) is the address the caller's frame slot holds.
    fn local_base(
        &mut self,
        stage: &mut Emit<'_, '_>,
        slot: u16,
        _miss: ir::Block,
    ) -> Option<ir::Value> {
        match self.homes.local_load(stage.builder, slot)? {
            (word, Rep::Word) => Some(word),
            _ => None,
        }
    }
    /// A register-kept field's store (`StorePlan::Variable`): its variable takes the register's word converted to the
    /// representation the field keeps, held only under the proof its lifetime gave the store (`StoredValue::with`).
    fn variable_store(
        &mut self,
        stage: &mut Emit<'_, '_>,
        register: Register,
        proof: quench_facts::held::StoredProof,
    ) -> Option<()> {
        let Some(StoreAt::Variable { variable, rep, .. }) = self.plans.store else {
            return None;
        };
        let (word, held) = self.operand(stage, Operand::register(register))?;
        let converted = convert(stage.builder, word, held, rep).ok()?;
        let value = quench_facts::held::StoredValue::with(converted, proof);
        stage.builder.def_var(variable, value.word());
        Some(())
    }
    fn stored_optional(
        &mut self,
        stage: &mut Emit<'_, '_>,
        register: Register,
    ) -> Option<ir::Value> {
        let (word, rep) = self.operand(stage, Operand::register(register))?;
        super::representation::convert(stage.builder, word, rep, Rep::Optional).ok()
    }
    /// A binary64 place takes the Number word of an int32 or binary64 register, and the Number-or-undefined binary64 of
    /// a value that may be `undefined` (an int32-or-absent word, `undefined`'s word), which keeps it apart from NaN.
    fn stored_number(
        &mut self,
        stage: &mut Emit<'_, '_>,
        register: Register,
        miss: ir::Block,
    ) -> Option<ir::Value> {
        use staged::ArithFrame as _;
        match self.operand(stage, Operand::register(register))? {
            (word, rep @ (Rep::MaybeNumber | Rep::Optional | Rep::Word)) => {
                convert(stage.builder, word, rep, Rep::MaybeNumber).ok()
            }
            _ => Some(self.number_operand(stage, Operand::register(register), miss)?.word()),
        }
    }
}
