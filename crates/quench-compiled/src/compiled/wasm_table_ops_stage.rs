//! The Wasm table, element-segment and data-segment operations of the u-jit, and the one
//! semantics they share with the interpreter. A table or segment operand is a binding
//! (`Slot::Binding`): the callout receives its environment slot, never a value. Every index,
//! length and delta is a 32-bit word, zero-extended to the callout; a reference is its bits, an
//! `I64` word, as `reference_callout` passes them. Each operation is one VM callout that runs
//! `Vm::wasm_table_op`, the operation the interpreter's arms run through `Vm::wasm_table_step`,
//! so the two tiers share the rule (`staged::wasm_table_ops`).

use super::wasm_table_walk::{TableSink, table};
use super::{CallContext, Emitter, Kind, Slot, Vm, finish_callout};
use crate::compiled::wasm_stitch::{REQUEST_IMM_SHIFT, REQUEST_SECOND_SHIFT};
use quench_emit::codegen::ir::{self, MemFlagsData};
use quench_runtime::bytecode::WideInstruction;
use quench_runtime::staged::machine::{Machine, MachineStage};
use quench_runtime::staged::wasm::Width;
use quench_runtime::staged::wasm_table_ops::TableOp;
use quench_runtime::staged::wasm_table_rules;
use quench_runtime::wasm::conversion::ScalarConversionOperator as Conversion;
use quench_runtime::bytecode::Register;
/// The mask of a table request's operand, once shifted down.
const REQUEST_OPERAND_MASK: u64 = 0xffff;
/// The mask of a table request's tag, its low byte.
const TABLE_TAG_MASK: u64 = 0xff;

/// The bytes of one word of the callout's result.
const WORD: u32 = size_of::<u64>() as u32;

/// The environment slot of a binding word `slot` names, or the undefined value when the
/// environment holds no binding there (which the analysis never admits).
fn bound(vm: &Vm, environment: super::Value, slot: u64) -> super::Value {
    vm.heap_reads()
        .environment_slot(environment, slot as usize)
        .unwrap_or(super::Value::UNDEFINED)
}

/// The VM's table or segment operation of `request`: the operation's tag in the low byte, its
/// first binding's environment slot in bits 8..24 and its second's in bits 24..40 (or the
/// segment a drop names, in the first). The words `a`, `b` and `c` are the operation's
/// `TableOp::words`, `value` its reference (`TableOp::value`), and its result word is written
/// to `out`. A trap raised by the operation propagates through `finish_callout`.
pub unsafe extern "C" fn table_op_callout(
    context: *mut CallContext,
    request: u64,
    a: u64,
    b: u64,
    c: u64,
    value: super::Value,
    out: *mut u64,
) -> i64 {
    // SAFETY: compiled code passes the context of its call, whose VM is suspended in it.
    let context = unsafe { &mut *context };
    let vm = unsafe { &mut *context.vm.cast::<Vm>() };
    let environment = context.env;
    let memory = context.memory;
    let result = table_op_result(vm, environment, memory, request, a, b, c, value);
    match result {
        Ok(word) => {
            // SAFETY: the emitted code gives `out` a stack word of its own for this call.
            unsafe { *out = word };
            0
        }
        Err(error) => finish_callout(context, Ok(Err(error))),
    }
}

/// The result of the table or segment operation `request` on `vm`, with its operands from the
/// instance's `environment` and `memory` and the words `a`, `b`, `c` and `value` (`table_op_callout`).
fn table_op_result(
    vm: &mut Vm,
    environment: super::Value,
    memory: super::Value,
    request: u64,
    a: u64,
    b: u64,
    c: u64,
    value: super::Value,
) -> Result<u64, super::JsError> {
    let first = (request >> REQUEST_IMM_SHIFT) & REQUEST_OPERAND_MASK;
    let second = (request >> REQUEST_SECOND_SHIFT) & REQUEST_OPERAND_MASK;
    match TableOp::from_tag(request & TABLE_TAG_MASK) {
        None => Err(super::JsError::validation(
            "invalid Wasm table operation".into(),
        )),
        Some(TableOp::SegmentDrop) => {
            vm.wasm_segment_drop(environment, first as usize);
            Ok(0)
        }
        Some(op) => {
            let tables = match op {
                TableOp::MemoryInit => [memory, bound(vm, environment, first)],
                TableOp::Copy | TableOp::Init => [
                    bound(vm, environment, first),
                    bound(vm, environment, second),
                ],
                _ => [bound(vm, environment, first), super::Value::UNDEFINED],
            };
            vm.wasm_table_op(op, tables, [a, b, c], value)
        }
    }
}

#[path = "wasm_table_ops_stage/transfer.rs"]
mod transfer;

#[quench_macros::ext(CompiledWasmTableOpsStageVm)]
impl Vm {
    /// Drops the segment bound at environment slot `slot` of `environment`: the binding holds the
    /// undefined value afterwards, which `memory.init` reads as a dropped segment.
    pub fn wasm_segment_drop(&mut self, environment: super::Value, slot: usize) {
        if let Some(bound) = self.environment_slot_mut(environment, slot) {
            *bound = super::Value::UNDEFINED;
        }
    }

    /// The interpreter's table or segment instruction `i` of frame `f`, run as `table_instruction`
    /// over the frame's registers, its result written to the result register.
    pub fn wasm_table_step(&mut self, f: usize, i: WideInstruction) -> Result<(), super::JsError> {
        let Some(op) = TableOp::of(i.op()) else {
            return Err(super::JsError::validation(
                "invalid Wasm table operation".into(),
            ));
        };
        if op == TableOp::SegmentDrop {
            let environment = self.frames[f].env;
            self.wasm_segment_drop(environment, i.imm() as usize);
            return Ok(());
        }
        if let Some(value) = self.table_instruction(op, i, |vm, register| vm.read(f, register))? {
            self.write(f, i.result_register(), value);
        }
        Ok(())
    }
}

impl Emitter<'_, '_> {
    /// A 32-bit word operand, zero-extended; an absent one is zero.
    fn table_word(&mut self, register: Option<Register>) -> ir::Value {
        match register {
            Some(register) => {
                let value = self.read(register, Kind::I32);
                self.zero_extend(value)
            }
            None => self.constant(Width::I64, 0),
        }
    }

    /// The stack word a callout writes its result to, and its address.
    fn result_slot(&mut self) -> ir::Value {
        let slot = self
            .body
            .core
            .builder
            .create_sized_stack_slot(ir::StackSlotData::new(
                ir::StackSlotKind::ExplicitSlot,
                WORD,
                WORD.trailing_zeros() as u8,
            ));
        wasm_table_rules::slot_address(self.machine(), slot, 0)
    }
    /// Lowers a table or segment step as the VM callout `table_op_callout`, whose status
    /// propagates. `first` is the request's first binding, its environment slot. Returns the
    /// callout's result word, read back from its out word.
    /// The address of a one-word stack slot, where a table callout writes its result.
    fn result_slot(&mut self) -> ir::Value {
        let slot = self.body.core.builder.create_sized_stack_slot(ir::StackSlotData::new(
            ir::StackSlotKind::ExplicitSlot,
            WORD,
            WORD.trailing_zeros() as u8,
        ));
        wasm_table_rules::slot_address(self.machine(), slot, 0)
    }

    fn table_callout(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        op: TableOp,
        first: u64,
    ) -> ir::Value {
        let request = self.table_request(pc, op, first);
        let [w0, w1, w2] = op.words(instruction);
        let a = self.table_word(w0);
        let b = self.table_word(w1);
        let c = self.table_word(w2);
        let value = match op.value(instruction) {
            Some(register) => self.read(register, Kind::Reference),
            None => self.constant(Width::I64, 0),
        };
        let context = self.body.core.context;
        let out = self.result_slot();
        let request = self.constant(Width::I64, request as i64);
        let target = crate::compiled::slow_paths::EngineSlowPath::TableOp;
        // The callout runs the table's operation, which may run JS (a grow's or fill's
        // conversions), so the frame's references are held across it.
        let roots = self.root();
        let status = wasm_table_rules::call_leaf(self.machine(), target, &[context, request, a, b, c, value, out]);
        self.unroot(roots);
        self.propagate(status);
        wasm_table_rules::load_word(self.machine(), Width::I64, MemFlagsData::trusted(), out, 0)
    }

    /// The request word of table operation `op` at `pc`: its tag, its first binding's environment
    /// slot `first`, and the environment slot of its second binding.
    fn table_request(&self, pc: usize, op: TableOp, first: u64) -> u64 {
        let second = match self.plan.seconds[pc] {
            Some(Slot::Binding(slot)) => u64::from(slot),
            _ => 0,
        };
        op.tag() | (first << REQUEST_IMM_SHIFT) | (second << REQUEST_SECOND_SHIFT)
    }

    /// Lowers a table or segment step through the walk `wasm_table_walk` makes.
    pub fn table(&mut self, pc: usize, instruction: WideInstruction, op: TableOp) {
        table(self, pc, instruction, op);
    }
}

/// The u-jit's table and segment operations: each one a callout, and the result it writes, the
/// walk `wasm_table_walk` makes.
impl TableSink for Emitter<'_, '_> {
    type Out = ();

    fn drop_segment(&mut self, pc: usize, instruction: WideInstruction, op: TableOp) {
        self.table_callout(pc, instruction, op, instruction.imm() as u64);
    }

    fn get(&mut self, pc: usize, instruction: WideInstruction, op: TableOp) {
        let first = u64::from(self.binding_slot(pc));
        let result = self.table_callout(pc, instruction, op, first);
        self.write(instruction.register_a(), Kind::Reference, result);
    }

    fn size_or_grow(&mut self, pc: usize, instruction: WideInstruction, op: TableOp) {
        let first = u64::from(self.binding_slot(pc));
        let result = self.table_callout(pc, instruction, op, first);
        let wrapped = self.convert(Conversion::WrapI64, result);
        self.write(instruction.register_a(), Kind::I32, wrapped);
    }

    fn update(&mut self, pc: usize, instruction: WideInstruction, op: TableOp) {
        let first = u64::from(self.binding_slot(pc));
        self.table_callout(pc, instruction, op, first);
    }
}
