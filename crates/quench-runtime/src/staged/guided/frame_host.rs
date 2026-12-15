//! `AllocationFrame`, `GlobalFrame`, `EnvironmentFrame` and `HostStepFrame` of the product. A hook
//! that defines a register internally leaves its slot at TOP, as the inner frame wrote it unseen.

use super::super::{Guided, GuidedWord};
use super::GuidedFrame;
use super::words::{inner, top, top_fact};
use crate::Value;
use crate::bytecode::Register;
use crate::staged::{
    Allocation, AllocationFrame, EnvironmentFrame, GatheredCall, GlobalBinding, GlobalFrame,
    GlobalName, HostStepFrame, LocalStep, Protocol, Stage,
};
use crate::typed_ir::Type;

impl<S: Stage, F: AllocationFrame<S>> AllocationFrame<Guided<S>> for GuidedFrame<'_, F> {
    fn activation_bytes(
        &mut self,
        stage: &mut Guided<S>,
        proof: crate::staged::lifetime::Alloc<crate::staged::lifetime::Region>,
        bytes: u32,
    ) -> Option<GuidedWord<S>> {
        self.inner.activation_bytes(stage.inner(), proof, bytes).map(top::<S>)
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
    fn define_element(
        &mut self,
        stage: &mut Guided<S>,
        array: GuidedWord<S>,
        index: u32,
        value: GuidedWord<S>,
    ) -> Option<()> {
        self.inner
            .define_element(stage.inner(), inner::<S>(array), index, inner::<S>(value))
    }
}

impl<S: Stage, F: GlobalFrame<S>> GlobalFrame<Guided<S>> for GuidedFrame<'_, F> {
    fn global_binding(&mut self, proof: S::Proof) -> GlobalBinding {
        self.inner.global_binding(proof)
    }
    fn global_unbound(
        &mut self,
        stage: &mut Guided<S>,
        destination: Register,
        atom: u32,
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
    fn global_lexical_declared(
        &mut self,
        stage: &mut Guided<S>,
        declaration: u32,
    ) -> Option<(GuidedWord<S>, Self::Fact)> {
        top_fact::<S, _>(
            self.inner
                .global_lexical_declared(stage.inner(), declaration),
        )
    }
    fn global_lexical_assign(
        &mut self,
        stage: &mut Guided<S>,
        declaration: u32,
        source: Register,
    ) -> Option<GuidedWord<S>> {
        self.inner
            .global_lexical_assign(stage.inner(), declaration, source)
            .map(top::<S>)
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
        atom: u32,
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
        atom: u32,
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
    fn global_write(
        &mut self,
        stage: &mut Guided<S>,
        source: Register,
        site: u16,
        value: GuidedWord<S>,
        initialize: bool,
    ) -> Option<()> {
        self.inner
            .global_write(stage.inner(), source, site, inner::<S>(value), initialize)
    }
    fn global_typeof(
        &mut self,
        stage: &mut Guided<S>,
        destination: Register,
        atom: u32,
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
    fn environment(&mut self, stage: &mut Guided<S>) -> Option<(GuidedWord<S>, Self::Fact)> {
        top_fact::<S, _>(self.inner.environment(stage.inner()))
    }
    fn environment_write(
        &mut self,
        stage: &mut Guided<S>,
        slot: u16,
        value: GuidedWord<S>,
        initialize: bool,
    ) -> Option<()> {
        self.inner
            .environment_write(stage.inner(), slot, inner::<S>(value), initialize)
    }
    #[cfg(not(stencil_build))]
    fn environment_copy(
        &mut self,
        stage: &mut Guided<S>,
        slot: u16,
        source: Register,
    ) -> Option<()> {
        self.inner.environment_copy(stage.inner(), slot, source)
    }
    fn arguments_length(
        &mut self,
        stage: &mut Guided<S>,
        slot: u16,
    ) -> Option<(GuidedWord<S>, Self::Fact)> {
        top_fact::<S, _>(self.inner.arguments_length(stage.inner(), slot))
    }
    fn argument(
        &mut self,
        stage: &mut Guided<S>,
        slot: u16,
        index: GuidedWord<S>,
    ) -> Option<(GuidedWord<S>, Self::Fact)> {
        top_fact::<S, _>(self.inner.argument(stage.inner(), slot, inner::<S>(index)))
    }
    fn arguments_binding(
        &mut self,
        stage: &mut Guided<S>,
        slot: u16,
    ) -> Option<(GuidedWord<S>, Self::Fact)> {
        top_fact::<S, _>(self.inner.arguments_binding(stage.inner(), slot))
    }
    fn scoped_name(
        &mut self,
        stage: &mut Guided<S>,
        destination: Register,
        receiver: Option<Register>,
        atom: u32,
    ) -> Option<()> {
        let done = self
            .inner
            .scoped_name(stage.inner(), destination, receiver, atom);
        self.define_slot(destination);
        done
    }
    fn scoped_store(
        &mut self,
        stage: &mut Guided<S>,
        atom: u32,
        value: GuidedWord<S>,
    ) -> Option<()> {
        self.inner
            .scoped_store(stage.inner(), atom, inner::<S>(value))
    }
    fn scoped_local_store(
        &mut self,
        stage: &mut Guided<S>,
        slot: u16,
        value: GuidedWord<S>,
    ) -> Option<()> {
        self.inner
            .scoped_local_store(stage.inner(), slot, inner::<S>(value))
    }
}

impl<S: Stage, F: HostStepFrame<S>> HostStepFrame<Guided<S>> for GuidedFrame<'_, F> {
    fn protocol(
        &mut self,
        stage: &mut Guided<S>,
        step: Protocol,
        operands: [Option<Register>; 2],
    ) -> Option<(GuidedWord<S>, Self::Fact)> {
        top_fact::<S, _>(self.inner.protocol(stage.inner(), step, operands))
    }
    fn global_name(
        &mut self,
        stage: &mut Guided<S>,
        name: GlobalName,
        source: Option<Register>,
    ) -> Option<(GuidedWord<S>, Self::Fact)> {
        top_fact::<S, _>(self.inner.global_name(stage.inner(), name, source))
    }
    fn name_call(
        &mut self,
        stage: &mut Guided<S>,
        atom: u32,
        site: u16,
    ) -> Option<[(GuidedWord<S>, Self::Fact); 2]> {
        self.inner
            .name_call(stage.inner(), atom, site)
            .map(|pair| pair.map(|(word, fact)| (top::<S>(word), fact)))
    }
    fn local_step(
        &mut self,
        stage: &mut Guided<S>,
        step: LocalStep,
        operand: Option<Register>,
    ) -> Option<(GuidedWord<S>, Self::Fact)> {
        top_fact::<S, _>(self.inner.local_step(stage.inner(), step, operand))
    }
    fn gathered_call(
        &mut self,
        stage: &mut Guided<S>,
        call: GatheredCall,
    ) -> Option<(GuidedWord<S>, Self::Fact)> {
        top_fact::<S, _>(self.inner.gathered_call(stage.inner(), call))
    }
    fn enumerated_get(
        &mut self,
        stage: &mut Guided<S>,
        base: Register,
        key: Register,
    ) -> Option<(GuidedWord<S>, Self::Fact)> {
        top_fact::<S, _>(self.inner.enumerated_get(stage.inner(), base, key))
    }
    fn delete_reference(
        &mut self,
        stage: &mut Guided<S>,
        base: Register,
        key: Register,
        strict: bool,
    ) -> Option<(GuidedWord<S>, Self::Fact)> {
        top_fact::<S, _>(
            self.inner
                .delete_reference(stage.inner(), base, key, strict),
        )
    }
    fn for_in_next(
        &mut self,
        stage: &mut Guided<S>,
        state: Register,
    ) -> Option<(GuidedWord<S>, Self::Fact)> {
        top_fact::<S, _>(self.inner.for_in_next(stage.inner(), state))
    }
    fn property_key(
        &mut self,
        stage: &mut Guided<S>,
        source: Register,
    ) -> Option<(GuidedWord<S>, Self::Fact)> {
        top_fact::<S, _>(self.inner.property_key(stage.inner(), source))
    }
}
