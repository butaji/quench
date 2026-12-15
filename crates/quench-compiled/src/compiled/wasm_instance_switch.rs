//! A native call into another instance: the call context takes the target's record
//! (`instance_context::SWITCHED`), the body of the target's code table runs, and the context's
//! own words return, exactly as in a call within one instance but for the context. The target's
//! environment is held in the VM's native roots for the call (`NativeRoots`), as no frame or
//! table need keep it alive while it runs; the call is made natively only where the target's
//! bodies take the arguments the caller passes (`InstanceContext::abi`) and the roots have room.

use super::instance_context::{InstanceContext, NativeRoots, SWITCHED};
use super::{CONTEXT_NATIVE_ROOTS, CallContext, Emitter, Vm, invariant, refresh_memory_length};
use crate::compiled_ext_traits::*;
use quench_emit::codegen::ir::{self, MemFlagsData, types};
use quench_runtime::staged::machine::MachineStage;
use quench_runtime::staged::wasm::Width;
use quench_runtime::staged::wasm_instance_rules::{self as rules, SwitchLayout};

/// The offsets of the record and the context the switch reads and writes.
const LAYOUT: SwitchLayout = SwitchLayout {
    abi: InstanceContext::ABI,
    table: InstanceContext::TABLE,
    environment: InstanceContext::ENV,
    memory_base: InstanceContext::MEMORY_BASE,
    roots: CONTEXT_NATIVE_ROOTS,
    root_depth: NativeRoots::DEPTH,
    root_capacity: NativeRoots::CAPACITY,
    root_slots: NativeRoots::SLOTS,
};

/// The width of a switched field's machine type.
fn field_width(ty: ir::Type) -> Width {
    if ty == types::I32 {
        Width::I32
    } else {
        Width::I64
    }
}

impl Emitter<'_, '_> {
    /// The call of the function at index `entry` of the instance at `record`, a row's other
    /// instance: its status jumps to `done`; an instance this artifact cannot call across, or one
    /// whose code table has no body for the function, leaves for `slow`.
    pub fn foreign_call(
        &mut self,
        record: ir::Value,
        entry: ir::Value,
        signature: &quench_runtime::WasmSignature,
        buffers: (ir::Value, ir::Value),
        (slow, done): (ir::Block, ir::Block),
    ) {
        let context = self.body.core.context;
        let flags = MemFlagsData::trusted();
        let abi = self.constant(Width::I64, self.memory.word() as i64);
        let lookup = self.body.core.builder.create_block();
        rules::foreign_room(
            self.machine(),
            LAYOUT,
            record,
            context,
            abi,
            (flags, invariant()),
            (lookup, slow),
        );
        rules::enter(self.machine(), lookup);
        let table = rules::load_word(self.machine(), Width::I64, flags, record, LAYOUT.table);
        let body = self.entry_body(table, entry, slow);
        let status = self.call_in_instance(record, body, signature, buffers);
        rules::goto(self.machine(), done, &[status]);
    }

    /// The call of `body` with the context switched to the instance at `record` and restored
    /// after it: the callee's memory is the record's, and its instance stays rooted throughout.
    fn call_in_instance(
        &mut self,
        record: ir::Value,
        body: quench_runtime::staged::machine::CallTarget<ir::Value>,
        signature: &quench_runtime::WasmSignature,
        buffers: (ir::Value, ir::Value),
    ) -> ir::Value {
        let context = self.body.core.context;
        let flags = MemFlagsData::trusted();
        let switched = switched_fields();
        let leaf = crate::compiled::slow_paths::EngineSlowPath::SwitchedMemoryLength;
        // The record's length is the one its code was last published with: the memory may have
        // grown since (TOD-1790), so the length is read from the memory itself on the way in,
        // and again on the way out, as the callee may have grown a memory the caller shares.
        let (saved, base, length) = rules::switch_in(
            self.machine(), LAYOUT, &switched, leaf, context, record, flags,
        );
        let depth = rules::push_root(self.machine(), LAYOUT, context, record, (flags, invariant()));
        let length = self.memory.length.then_some(length);
        let status = self.call_body(body, signature, buffers, (base, length));
        rules::pop_root(self.machine(), LAYOUT, context, (flags, invariant()), depth);
        rules::restore_in(self.machine(), &switched, leaf, context, flags, saved);
        status
    }
}

/// The fields of the instance record a switch saves and restores, with their widths.
fn switched_fields() -> Vec<(i32, i32, Width)> {
    SWITCHED
        .iter()
        .map(|(at, from, ty)| (*at, *from, field_width(*ty)))
        .collect()
}

/// The length of the memory of the instance the context runs now, read from the memory and
/// written to the context, which every access after it reads (`WasmMemory::memory_length`).
pub(super) unsafe extern "C" fn switched_memory_length(context: *mut CallContext) -> u64 {
    // SAFETY: compiled code passes the context `run_compiled` made, whose VM is suspended in
    // that call.
    let context = unsafe { &mut *context };
    let vm = unsafe { &*context.vm.cast::<Vm>() };
    refresh_memory_length(context, vm);
    context.memory_length
}
