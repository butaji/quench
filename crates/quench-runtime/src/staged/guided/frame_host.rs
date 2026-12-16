//! `AllocationFrame`, `GlobalFrame`, `EnvironmentFrame` and `HostStepFrame` of the product. A hook
//! that defines a register internally leaves its slot at TOP, as the inner frame wrote it unseen.

use crate::bytecode::Atom;
use super::super::{Guided, GuidedWord};
use super::GuidedFrame;
use super::words::{inner, top, top_fact};
use crate::Value;
use crate::bytecode::Register;
use crate::staged::{
    Allocation, AllocationFrame, EnvironmentFrame, GatheredCall, GlobalBinding, GlobalFrame,
    GlobalName, HostStepFrame, LocalStep, Protocol, Stage, Strictness,
};
use crate::typed_ir::Type;

impl<S: Stage, F: AllocationFrame<S>> AllocationFrame<Guided<S>> for GuidedFrame<'_, F> {
    forward_stage! {
        to self.inner;
        via Guided::<S>::inner;
        lower inner::<S>, super::words::inner_cond::<S>;
        lift top::<S>, super::words::top_cond::<S>;
        mut {
            fn activation_bytes(
                &mut self,
                @stage stage: &mut Guided<S>,
                proof: crate::staged::lifetime::Region,
                bytes: u32,
            ) -> Option<GuidedWord<S>> => opt_word;
            fn define_element(
                &mut self,
                @stage stage: &mut Guided<S>,
                @word array: GuidedWord<S>,
                index: u32,
                @word value: GuidedWord<S>,
            ) -> Option<()> => pass;
        }
        shared {}
    }

    fn allocate_value(
        &mut self,
        stage: &mut Guided<S>,
        destination: Register,
        allocation: Allocation,
        proof: S::Proof,
    ) -> Option<GuidedWord<S>> {
        let word = self
            .inner
            .allocate_value(stage.inner(), destination, allocation, proof);
        self.define_slot(destination);
        word.map(top::<S>)
    }
}

impl<S: Stage, F: GlobalFrame<S>> GlobalFrame<Guided<S>> for GuidedFrame<'_, F> {
    forward_stage! {
        to self.inner;
        via Guided::<S>::inner;
        lower inner::<S>, super::words::inner_cond::<S>;
        lift top::<S>, super::words::top_cond::<S>;
        mut {
            fn global_binding(&mut self, proof: &S::Proof) -> GlobalBinding => pass;
            fn global_lexical_declared(
                &mut self,
                @stage stage: &mut Guided<S>,
                declaration: u32,
            ) -> Option<(GuidedWord<S>, Self::Fact)> => opt_pair;
            fn global_lexical_assign(
                &mut self,
                @stage stage: &mut Guided<S>,
                declaration: u32,
                source: Register,
            ) -> Option<GuidedWord<S>> => opt_word;
            fn global_write(
                &mut self,
                @stage stage: &mut Guided<S>,
                source: Register,
                site: u16,
                @word value: GuidedWord<S>,
                initialize: bool,
            ) -> Option<()> => pass;
        }
        shared {}
    }

    fn global_unbound(
        &mut self,
        stage: &mut Guided<S>,
        destination: Register,
        atom: Atom,
    ) -> Option<()> {
        let done = self.inner.global_unbound(stage.inner(), destination, atom);
        self.define_slot(destination);
        done
    }
    fn global_constant(
        &mut self,
        stage: &mut Guided<S>,
        destination: Register,
        value: Value,
    ) -> Option<()> {
        let done = self
            .inner
            .global_constant(stage.inner(), destination, value);
        self.define_slot(destination);
        done
    }
    fn global_lexical(
        &mut self,
        stage: &mut Guided<S>,
        destination: Register,
        address: u64,
        proof: S::Proof,
    ) -> Option<()> {
        let done = self
            .inner
            .global_lexical(stage.inner(), destination, address, proof);
        self.define_slot(destination);
        done
    }
    fn global_held(
        &mut self,
        stage: &mut Guided<S>,
        destination: Register,
        value: Value,
        ty: Type,
    ) -> Option<()> {
        let done = self
            .inner
            .global_held(stage.inner(), destination, value, ty);
        self.define_slot(destination);
        done
    }
    fn global_frozen(
        &mut self,
        stage: &mut Guided<S>,
        destination: Register,
        atom: Atom,
        site: u16,
        value: Value,
        ty: Type,
        proof: S::Proof,
    ) -> Option<()> {
        let done =
            self.inner
                .global_frozen(stage.inner(), destination, atom, site, value, ty, proof);
        self.define_slot(destination);
        done
    }
    fn global_read(
        &mut self,
        stage: &mut Guided<S>,
        destination: Register,
        atom: Atom,
        site: u16,
        ty: Type,
        proof: S::Proof,
    ) -> Option<()> {
        let done = self
            .inner
            .global_read(stage.inner(), destination, atom, site, ty, proof);
        self.define_slot(destination);
        done
    }
    fn global_typeof(
        &mut self,
        stage: &mut Guided<S>,
        destination: Register,
        atom: Atom,
        site: u16,
    ) -> Option<()> {
        let done = self
            .inner
            .global_typeof(stage.inner(), destination, atom, site);
        self.define_slot(destination);
        done
    }
}

impl<S: Stage, F: EnvironmentFrame<S>> EnvironmentFrame<Guided<S>> for GuidedFrame<'_, F> {
    forward_stage! {
        to self.inner;
        via Guided::<S>::inner;
        lower inner::<S>, super::words::inner_cond::<S>;
        lift top::<S>, super::words::top_cond::<S>;
        mut {
            fn environment(&mut self, @stage stage: &mut Guided<S>, slot: u16) -> Option<(GuidedWord<S>, Self::Fact)> => opt_pair;
            fn environment_write(
                &mut self,
                @stage stage: &mut Guided<S>,
                slot: u16,
                @word value: GuidedWord<S>,
                initialize: bool,
            ) -> Option<()> => pass;
            #[cfg(not(stencil_build))]
            fn environment_copy(
                &mut self,
                @stage stage: &mut Guided<S>,
                slot: u16,
                source: Register,
            ) -> Option<()> => pass;
            fn arguments_length(
                &mut self,
                @stage stage: &mut Guided<S>,
                slot: u16,
            ) -> Option<(GuidedWord<S>, Self::Fact)> => opt_pair;
            fn argument(
                &mut self,
                @stage stage: &mut Guided<S>,
                slot: u16,
                @word index: GuidedWord<S>,
            ) -> Option<(GuidedWord<S>, Self::Fact)> => opt_pair;
            fn arguments_binding(
                &mut self,
                @stage stage: &mut Guided<S>,
                slot: u16,
            ) -> Option<(GuidedWord<S>, Self::Fact)> => opt_pair;
            fn scoped_store(
                &mut self,
                @stage stage: &mut Guided<S>,
                atom: Atom,
                @word value: GuidedWord<S>,
            ) -> Option<()> => pass;
            fn scoped_local_store(
                &mut self,
                @stage stage: &mut Guided<S>,
                slot: u16,
                @word value: GuidedWord<S>,
            ) -> Option<()> => pass;
        }
        shared {}
    }

    fn scoped_name(
        &mut self,
        stage: &mut Guided<S>,
        destination: Register,
        receiver: Option<Register>,
        atom: Atom,
    ) -> Option<()> {
        let done = self
            .inner
            .scoped_name(stage.inner(), destination, receiver, atom);
        self.define_slot(destination);
        done
    }
}

impl<S: Stage, F: HostStepFrame<S>> HostStepFrame<Guided<S>> for GuidedFrame<'_, F> {
    forward_stage! {
        to self.inner;
        via Guided::<S>::inner;
        lower inner::<S>, super::words::inner_cond::<S>;
        lift top::<S>, super::words::top_cond::<S>;
        mut {
            fn protocol(
                &mut self,
                @stage stage: &mut Guided<S>,
                step: Protocol,
                operands: [Option<Register>; 2],
            ) -> Option<(GuidedWord<S>, Self::Fact)> => opt_pair;
            fn global_name(
                &mut self,
                @stage stage: &mut Guided<S>,
                name: GlobalName,
                source: Option<Register>,
            ) -> Option<(GuidedWord<S>, Self::Fact)> => opt_pair;
            fn local_step(
                &mut self,
                @stage stage: &mut Guided<S>,
                step: LocalStep,
                operand: Option<Register>,
            ) -> Option<(GuidedWord<S>, Self::Fact)> => opt_pair;
            fn gathered_call(
                &mut self,
                @stage stage: &mut Guided<S>,
                call: GatheredCall,
            ) -> Option<(GuidedWord<S>, Self::Fact)> => opt_pair;
            fn enumerated_get(
                &mut self,
                @stage stage: &mut Guided<S>,
                base: Register,
                key: Register,
            ) -> Option<(GuidedWord<S>, Self::Fact)> => opt_pair;
            fn for_in_next(
                &mut self,
                @stage stage: &mut Guided<S>,
                state: Register,
            ) -> Option<(GuidedWord<S>, Self::Fact)> => opt_pair;
            fn property_key(
                &mut self,
                @stage stage: &mut Guided<S>,
                source: Register,
            ) -> Option<(GuidedWord<S>, Self::Fact)> => opt_pair;
        }
        shared {}
    }

    fn name_call(
        &mut self,
        stage: &mut Guided<S>,
        atom: Atom,
        site: u16,
    ) -> Option<[(GuidedWord<S>, Self::Fact); 2]> {
        self.inner
            .name_call(stage.inner(), atom, site)
            .map(|pair| pair.map(|(word, fact)| (top::<S>(word), fact)))
    }
    fn delete_reference<T: Strictness>(
        &mut self,
        stage: &mut Guided<S>,
        base: Register,
        key: Register,
    ) -> Option<(GuidedWord<S>, Self::Fact)> {
        top_fact::<S, _>(self.inner.delete_reference::<T>(stage.inner(), base, key))
    }
}
