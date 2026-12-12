//! The forwarders of the frame wrappers (`PlannedPlaces`, `PlacesView`, `DirectFrame`): each holds a row's `places`
//! as `places` and answers the register frame by delegating to it. A wrapper invokes the groups it forwards inside
//! its `Frame<Concrete>` impl; the methods it overrides stay in that impl.

/// The `Frame` associated types and the register-frame forwarders every wrapper delegates to `places`: `fact`, and
/// the write, this, constant, branch and jump steps.
macro_rules! forward_places {
    () => {
        type Fact = Representation;
        type Control = ();

        #[inline(always)]
        fn fact(&self, register: Register) -> Representation {
            self.places.fact(register)
        }

        #[inline(always)]
        fn write(
            &mut self,
            stage: &mut Concrete,
            register: Register,
            value: u64,
            fact: Representation,
        ) {
            self.places.write(stage, register, value, fact)
        }

        #[inline(always)]
        fn this(&mut self, stage: &mut Concrete) -> u64 {
            self.places.this(stage)
        }

        #[inline(always)]
        fn define_this(&mut self, stage: &mut Concrete, destination: Register, this: u64) {
            self.places.define_this(stage, destination, this)
        }

        #[inline(always)]
        fn constant(&mut self, stage: &mut Concrete, constant: Constant) -> (u64, Representation) {
            self.places.constant(stage, constant)
        }

        #[inline(always)]
        fn truthiness(&mut self, stage: &mut Concrete, register: Register) -> Option<bool> {
            self.places.truthiness(stage, register)
        }

        #[inline(always)]
        fn branch(&mut self, stage: &mut Concrete, condition: bool) {
            self.places.branch(stage, condition)
        }

        #[inline(always)]
        fn jump(&mut self, stage: &mut Concrete) {
            self.places.jump(stage)
        }

        #[inline(always)]
        fn boolean(&mut self, stage: &mut Concrete, condition: bool) -> (u64, Representation) {
            self.places.boolean(stage, condition)
        }
    };
}

/// The local-slot and heap-record forwarders of the wrappers whose frame reads the row's places for them
/// (`PlannedPlaces`, `PlacesView`).
macro_rules! forward_places_locals {
    () => {
        #[inline(always)]
        fn load_local(
            &mut self,
            stage: &mut Concrete,
            slot: u16,
            miss: Option<()>,
        ) -> Option<(u64, Representation)> {
            self.places.load_local(stage, slot, miss)
        }

        #[inline(always)]
        fn store_local(
            &mut self,
            stage: &mut Concrete,
            slot: u16,
            value: u64,
            miss: Option<()>,
        ) -> bool {
            self.places.store_local(stage, slot, value, miss)
        }

        #[inline(always)]
        fn heap_records(&mut self, stage: &mut Concrete) -> Option<(u64, u64, u64)> {
            self.places.heap_records(stage)
        }
    };
}

/// The operand and fact forwarders of the arithmetic frame (`ArithFrame`): the places' operand reads, the
/// no-op `miss`, and the int and number facts.
macro_rules! forward_arith_places {
    () => {
        #[inline(always)]
        fn int_operand(
            &mut self,
            stage: &mut Concrete,
            operand: Operand,
            miss: (),
        ) -> Option<crate::staged::Int32<u64>> {
            self.places.int_operand(stage, operand, miss)
        }

        #[inline(always)]
        fn number_operand(
            &mut self,
            stage: &mut Concrete,
            operand: Operand,
            miss: (),
        ) -> Option<crate::staged::Float64<u64>> {
            self.places.number_operand(stage, operand, miss)
        }

        #[inline(always)]
        fn prove_number(&mut self, stage: &mut Concrete, register: Register, miss: ()) -> Option<()> {
            self.places.prove_number(stage, register, miss)
        }

        #[inline(always)]
        fn miss(&self) {}

        #[inline(always)]
        fn int_fact(&self) -> Representation {
            self.places.int_fact()
        }

        #[inline(always)]
        fn number_fact(&self) -> Representation {
            self.places.number_fact()
        }
    };
}

/// The property plan of a wrapper that runs no property plan of its own (`NoPlans`).
macro_rules! forward_no_plans {
    () => {
        type Plans = crate::staged::NoPlans;
        fn plans(&self) -> crate::staged::NoPlans {
            crate::staged::NoPlans
        }
    };
}
