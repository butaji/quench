//! `WasmFrame`, `PrologueFrame` and `IterationFrame` of the product. A Wasm register a hook writes
//! is defined in its own representation, so its slot is left at TOP.

use super::super::{Guided, GuidedWord};
use super::GuidedFrame;
use super::words::{inner, map_in_place, top};
use crate::bytecode::Register;
use crate::staged::call_iteration::IterationFrame;
use crate::staged::call_iteration::{InPlace, StepAtoms};
use crate::staged::wasm::V128_BYTES;
use crate::staged::{Constant, PrologueFrame, Stage, WasmFrame, WasmRep};

impl<S: Stage, F: WasmFrame<S>> WasmFrame<Guided<S>> for GuidedFrame<'_, F> {
    fn wasm_read(
        &mut self,
        stage: &mut Guided<S>,
        register: Register,
        rep: WasmRep,
    ) -> Option<GuidedWord<S>> {
        self.inner
            .wasm_read(stage.inner(), register, rep)
            .map(top::<S>)
    }
    fn wasm_write(
        &mut self,
        stage: &mut Guided<S>,
        register: Register,
        word: GuidedWord<S>,
        rep: WasmRep,
    ) -> Option<GuidedWord<S>> {
        let written = self
            .inner
            .wasm_write(stage.inner(), register, inner::<S>(word), rep);
        self.define_slot(register);
        written.map(top::<S>)
    }
    fn raw_read(&mut self, stage: &mut Guided<S>, register: Register) -> Option<GuidedWord<S>> {
        self.inner.raw_read(stage.inner(), register).map(top::<S>)
    }
    fn raw_write(
        &mut self,
        stage: &mut Guided<S>,
        register: Register,
        word: GuidedWord<S>,
    ) -> Option<GuidedWord<S>> {
        let written = self
            .inner
            .raw_write(stage.inner(), register, inner::<S>(word));
        self.define_slot(register);
        written.map(top::<S>)
    }
    fn wasm_global_load(
        &mut self,
        stage: &mut Guided<S>,
        binding: GuidedWord<S>,
    ) -> Option<GuidedWord<S>> {
        self.inner
            .wasm_global_load(stage.inner(), inner::<S>(binding))
            .map(top::<S>)
    }
    fn wasm_global_store(
        &mut self,
        stage: &mut Guided<S>,
        binding: GuidedWord<S>,
        value: GuidedWord<S>,
    ) -> Option<()> {
        self.inner
            .wasm_global_store(stage.inner(), inner::<S>(binding), inner::<S>(value))
    }
    fn wasm_instance_slot(&mut self, stage: &mut Guided<S>, slot: u32) -> Option<GuidedWord<S>> {
        self.inner
            .wasm_instance_slot(stage.inner(), slot)
            .map(top::<S>)
    }
    fn vector(&mut self, stage: &mut Guided<S>, register: Register) -> Option<[u8; V128_BYTES]> {
        self.inner.vector(stage.inner(), register)
    }
    fn vector_constant(
        &mut self,
        stage: &mut Guided<S>,
        constant: Constant,
    ) -> Option<[u8; V128_BYTES]> {
        self.inner.vector_constant(stage.inner(), constant)
    }
    fn set_vector(
        &mut self,
        stage: &mut Guided<S>,
        register: Register,
        bytes: [u8; V128_BYTES],
    ) -> Option<GuidedWord<S>> {
        let written = self.inner.set_vector(stage.inner(), register, bytes);
        self.define_slot(register);
        written.map(top::<S>)
    }
    fn direct_memory(&mut self) -> Option<&mut [u8]> {
        self.inner.direct_memory()
    }
    fn wasm_memory(
        &mut self,
        stage: &mut Guided<S>,
        register: Register,
    ) -> Option<(&mut [u8], bool)> {
        self.inner.wasm_memory(stage.inner(), register)
    }
    fn wasm_memory_page_bits(&mut self, stage: &mut Guided<S>, register: Register) -> Option<u32> {
        self.inner.wasm_memory_page_bits(stage.inner(), register)
    }
}

impl<S: Stage, F: PrologueFrame<S>> PrologueFrame<Guided<S>> for GuidedFrame<'_, F> {
    fn tier_prologue(
        &mut self,
        stage: &mut Guided<S>,
        function: u32,
        parameters: u16,
    ) -> Option<Self::Control> {
        self.inner
            .tier_prologue(stage.inner(), function, parameters)
    }
    fn body_entry(
        &mut self,
        stage: &mut Guided<S>,
        function: u32,
        binds_this: bool,
    ) -> Option<Self::Control> {
        self.inner.body_entry(stage.inner(), function, binds_this)
    }
}

impl<S: Stage, F: IterationFrame<S>> IterationFrame<Guided<S>> for GuidedFrame<'_, F> {
    type Control = <F as IterationFrame<S>>::Control;

    fn window(&mut self, stage: &mut Guided<S>) -> GuidedWord<S> {
        top::<S>(self.inner.window(stage.inner()))
    }
    fn register(&mut self, stage: &mut Guided<S>, register: Register) -> GuidedWord<S> {
        (
            self.inner.register(stage.inner(), register),
            self.slot_value(register),
        )
    }
    fn atoms(&mut self) -> StepAtoms {
        self.inner.atoms()
    }
    fn step_in_place(
        &mut self,
        stage: &mut Guided<S>,
        method: GuidedWord<S>,
        iterator: GuidedWord<S>,
    ) -> Option<InPlace<GuidedWord<S>>> {
        self.inner
            .step_in_place(stage.inner(), inner::<S>(method), inner::<S>(iterator))
            .map(|in_place| map_in_place(in_place, top::<S>))
    }
    fn continues(&mut self, yielded: bool) -> <F as IterationFrame<S>>::Control {
        self.inner.continues(yielded)
    }
}
