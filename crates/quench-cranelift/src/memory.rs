//! The memory family of the machine: allocation, loads and stores, and the edge calls they need.
//!
//! Every access is trusted: the facts that chose the [`Place`] proved the address, so the flags
//! say aligned and notrap and no check is emitted.

use cranelift_codegen::ir::{
    self, AbiParam, InstBuilder, MemFlagsData, Signature, StackSlotData, StackSlotKind, Value, types,
};
use quench_machine::{Place, Slot};

use crate::Clif;
use crate::Sink;

/// Alignment of every cell, as a shift: `1 << 3` is the 8-byte word of a pointer or tagged value.
const ALIGN_SHIFT: u8 = 3;

/// The memory flags of an access to `place`: the facts proved the address, so it is aligned and
/// never traps.
const fn flags(place: Place) -> MemFlagsData {
    match place {
        Place::Register | Place::Frame | Place::Region | Place::Static | Place::Heap => {
            MemFlagsData::trusted()
        }
    }
}

/// Whether a value of `slot` can hold a heap reference, and so needs a barrier when stored into
/// a place that the collector traces.
const fn holds_reference(slot: Slot) -> bool {
    match slot {
        Slot::Tagged | Slot::Address => true,
        Slot::Bit | Slot::I32 | Slot::I64 | Slot::F64 | Slot::F32 => false,
    }
}

impl<S: Sink> Clif<'_, S> {
    /// Call runtime edge `id` with `args` of types `params` and results `results`; returns its results.
    pub(crate) fn call_edge(
        &mut self,
        id: u32,
        params: &[ir::Type],
        results: &[ir::Type],
        args: &[Value],
    ) -> Vec<Value> {
        let mut signature = Signature::new(self.builder.func.signature.call_conv);
        signature
            .params
            .extend(params.iter().map(|&ty| AbiParam::new(ty)));
        signature
            .returns
            .extend(results.iter().map(|&ty| AbiParam::new(ty)));
        let callee = self.sink.edge(&mut self.builder.func, id, &signature);
        let call = self.builder.ins().call(callee, args);
        self.builder.inst_results(call).to_vec()
    }

    /// Allocate `bytes` in `place`: a stack slot for `Register` and `Frame`, an edge call for
    /// `Region` and `Heap`, and a static data object for `Static`.
    pub(crate) fn emit_allocate(&mut self, place: Place, bytes: u32) -> Value {
        match place {
            Place::Register | Place::Frame => self.frame_address(bytes),
            Place::Region => self.call_allocate(self.edges.region_allocate, bytes),
            Place::Heap => self.call_allocate(self.edges.heap_allocate, bytes),
            Place::Static => {
                let data = self.sink.data(&mut self.builder.func, bytes);
                self.builder.ins().symbol_value(self.pointer, data)
            }
        }
    }

    /// Load a `slot`-typed value from `base + offset` in `place`.
    pub(crate) fn emit_load(
        &mut self,
        place: Place,
        slot: Slot,
        base: Value,
        offset: i32,
    ) -> Value {
        let ty = self.ty(slot);
        self.builder.ins().load(ty, flags(place), base, offset)
    }

    /// Store `value` at `base + offset` in `place`; a reference stored into a traced place is
    /// reported to the barrier edge with the address of the cell.
    pub(crate) fn emit_store(
        &mut self,
        place: Place,
        slot: Slot,
        base: Value,
        offset: i32,
        value: Value,
    ) {
        self.builder.ins().store(flags(place), value, base, offset);
        if place.needs_barrier() && holds_reference(slot) {
            let cell = self.builder.ins().iadd_imm_s(base, i64::from(offset));
            let barrier = self.edges.barrier;
            let pointer = self.pointer;
            self.call_edge(barrier, &[pointer, types::I64], &[], &[cell, value]);
        }
    }

    /// Address of a fresh stack slot of `bytes`: the register image of a `Register` cell, or the
    /// frame cell of a `Frame` cell. A register has no memory identity, but the Cranelift lowering
    /// keeps its image in a stack slot, which the backend may then promote to a register.
    fn frame_address(&mut self, bytes: u32) -> Value {
        let data = StackSlotData::new(StackSlotKind::ExplicitSlot, bytes, ALIGN_SHIFT);
        let slot = self.builder.create_sized_stack_slot(data);
        self.builder.ins().stack_addr(self.pointer, slot, 0)
    }

    /// Call allocation edge `id` for `bytes` and return the address it yields.
    fn call_allocate(&mut self, id: u32, bytes: u32) -> Value {
        let size = self.builder.ins().iconst(types::I64, i64::from(bytes));
        let pointer = self.pointer;
        self.call_edge(id, &[types::I64], &[pointer], &[size])[0]
    }
}
