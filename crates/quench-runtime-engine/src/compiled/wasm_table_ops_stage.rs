//! The Wasm table, element-segment and data-segment operations of the u-jit, and the one
//! semantics they share with the interpreter. A table or segment operand is a binding
//! (`Slot::Binding`): the callout receives its environment slot, never a value. Every index,
//! length and delta is a 32-bit word, zero-extended to the callout; a reference is its bits, an
//! `I64` word, as `reference_callout` passes them. Each operation is one VM callout that runs
//! `Vm::wasm_table_op`, the operation the interpreter's arms run through `Vm::wasm_table_step`,
//! so the two tiers share the rule (`staged::wasm_table_ops`).

use super::wasm_instance_stage::value_kind;
use super::{Analysis, AnalysisState, CallContext, Emitter, Kind, Slot, Vm, finish_callout};
use crate::compiled::wasm_stitch::{REQUEST_IMM_SHIFT, REQUEST_SECOND_SHIFT};
#[allow(unused_imports)]
use crate::ext_traits::*;
use cranelift_codegen::ir::{self, MemFlagsData};
use quench_runtime::bytecode::{Function, WideInstruction};
use quench_runtime::staged::machine::{MachineAccess, MachineStage};
use quench_runtime::staged::wasm::Width;
use quench_runtime::staged::wasm_table_ops::TableOp;
use quench_runtime::wasm::conversion::ScalarConversionOperator as Conversion;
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
pub(crate) unsafe extern "C" fn table_op_callout(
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

#[quench_macros::ext(CompiledWasmTableOpsStageVm)]
impl Vm {
    /// The operation `op` over decoded operands: the one semantics the interpreter and the u-jit's
    /// callout both run. `tables` are the table (or, for `memory.init`, the memory) and the
    /// second table or segment, `words` the operation's `TableOp::words` (zero-extended indices),
    /// `value` its reference. Returns the result word: a get's reference bits, a size, a grow's
    /// size before (`u64::MAX` where it cannot grow), else zero. Checks run before any write.
    pub(crate) fn wasm_table_op(
        &mut self,
        op: TableOp,
        tables: [super::Value; 2],
        words: [u64; 3],
        value: super::Value,
    ) -> Result<u64, super::JsError> {
        let [table, source] = tables;
        let [first, second, third] = words;
        Ok(match op {
            TableOp::Size => self.wasm_table_elements(table)?.len() as u64,
            TableOp::Get => self.wasm_table_get(table, first)?.to_bits(),
            TableOp::Set => {
                self.wasm_table_fill(table, first, value, 1)?;
                0
            }
            TableOp::Grow => self
                .wasm_table_grow(table, value, first)?
                .unwrap_or(u64::MAX),
            TableOp::Fill => {
                self.wasm_table_fill(table, first, value, second)?;
                0
            }
            TableOp::Copy | TableOp::Init | TableOp::MemoryInit => {
                self.wasm_bulk_op(op, [table, source], [first, second, third])?;
                0
            }
            TableOp::SegmentDrop => 0,
        })
    }

    /// Runs the copy, `init` or `memory.init` operation `op` over its tables, or its memory and
    /// segment, with the operands `wasm_table_op` decoded.
    fn wasm_bulk_op(
        &mut self,
        op: TableOp,
        [table, source]: [super::Value; 2],
        [first, second, third]: [u64; 3],
    ) -> Result<(), super::JsError> {
        match op {
            TableOp::Copy => {
                self.wasm_table_copy(table, source, first, second, third)?;
            }
            TableOp::Init => {
                self.wasm_table_init(table, source, first, second, third)?;
            }
            _ => {
                let source = (source != super::Value::UNDEFINED).then_some(source);
                self.wasm_copy_bytes(table, source, first, second, third)?;
            }
        }
        Ok(())
    }

    /// Drops the segment bound at environment slot `slot` of `environment`: the binding holds the
    /// undefined value afterwards, which `memory.init` reads as a dropped segment.
    pub(crate) fn wasm_segment_drop(&mut self, environment: super::Value, slot: usize) {
        if let Some(bound) = self.environment_slot_mut(environment, slot) {
            *bound = super::Value::UNDEFINED;
        }
    }

    /// The interpreter's table or segment instruction `i` of frame `f`: its operands decoded as
    /// the staged rule names them (`TableOp::bindings`, `words`, `value`), then `wasm_table_op`,
    /// its result written to the result register. An index is converted by the type of the table
    /// it indexes, as the Wasm operation names it.
    pub(crate) fn wasm_table_step(
        &mut self,
        f: usize,
        i: WideInstruction,
    ) -> Result<(), super::JsError> {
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
        let register = |register: Option<u16>| register.unwrap_or(0);
        let (first_register, second_register) = op.bindings(i);
        let first = self.read(f, register(first_register));
        let source = match second_register {
            Some(second) => self.read(f, second),
            None => super::Value::UNDEFINED,
        };
        let (first, source) = self.table_source_operands(f, i, op, first, source);
        let [w0, w1, w2] = op.words(i).map(|word| word.map(|word| self.read(f, word)));
        let value = op
            .value(i)
            .map_or(super::Value::UNDEFINED, |value| self.read(f, value));
        let words = self.table_op_words(op, first, source, [w0, w1, w2])?;
        let word = self.wasm_table_op(op, [first, source], words, value)?;
        self.write_table_result(f, i, op, first, word)
    }

    /// The operands of `op` as the callout takes them. `memory.init` writes the memory in register `a` from the
    /// segment its binding names (`b`): the operation takes them as (memory, segment).
    fn table_source_operands(
        &mut self,
        f: usize,
        i: WideInstruction,
        op: TableOp,
        first: super::Value,
        source: super::Value,
    ) -> (super::Value, super::Value) {
        if op == TableOp::MemoryInit {
            (self.read(f, i.a()), first)
        } else {
            (first, source)
        }
    }

    /// The input and length words of an `init` operation: both are i32 operands, after the output.
    fn init_input_and_length(
        &mut self,
        first: super::Value,
        w1: Option<super::Value>,
        w2: Option<super::Value>,
    ) -> Result<(u64, u64), super::JsError> {
        let input = self.wasm_index_operand(w1.unwrap_or(first), quench_runtime::WasmType::I32)?;
        let length = self.wasm_index_operand(w2.unwrap_or(first), quench_runtime::WasmType::I32)?;
        Ok((input, length))
    }

    /// The operands `wasm_table_op` takes after the first and source values: indexes and lengths,
    /// each converted by the table or memory or index type it names.
    fn table_op_words(
        &mut self,
        op: TableOp,
        first: super::Value,
        source: super::Value,
        [w0, w1, w2]: [Option<super::Value>; 3],
    ) -> Result<[u64; 3], super::JsError> {
        Ok(match op {
            TableOp::Size | TableOp::SegmentDrop => [0, 0, 0],
            TableOp::Get | TableOp::Set => {
                let index = self.wasm_table_index(first, w0.unwrap_or(first))?;
                [index, 0, 0]
            }
            TableOp::Grow => [self.wasm_table_index(first, w0.unwrap_or(first))?, 0, 0],
            TableOp::Fill => {
                let index = self.wasm_table_index(first, w0.unwrap_or(first))?;
                let length_type = self.wasm_table_index_type(first)?;
                let length = self.wasm_index_operand(w1.unwrap_or(first), length_type)?;
                [index, length, 0]
            }
            TableOp::Copy => self.table_copy_words(first, source, [w0, w1, w2])?,
            TableOp::Init => {
                let output = self.wasm_table_index(first, w0.unwrap_or(first))?;
                let (input, length) = self.init_input_and_length(first, w1, w2)?;
                [output, input, length]
            }
            TableOp::MemoryInit => {
                let output = self.wasm_memory_index(first, w0.unwrap_or(first))?;
                let (input, length) = self.init_input_and_length(first, w1, w2)?;
                [output, input, length]
            }
        })
    }

    /// The operands of a table copy: the destination and source indexes, and the length, which
    /// is an i64 only where both tables index by i64.
    fn table_copy_words(
        &mut self,
        first: super::Value,
        source: super::Value,
        [w0, w1, w2]: [Option<super::Value>; 3],
    ) -> Result<[u64; 3], super::JsError> {
        let destination = self.wasm_table_index(first, w0.unwrap_or(first))?;
        let source_index = self.wasm_table_index(source, w1.unwrap_or(first))?;
        let length_type = match (
            self.wasm_table_index_type(first)?,
            self.wasm_table_index_type(source)?,
        ) {
            (quench_runtime::WasmType::I64, quench_runtime::WasmType::I64) => {
                quench_runtime::WasmType::I64
            }
            _ => quench_runtime::WasmType::I32,
        };
        let length = self.wasm_index_operand(w2.unwrap_or(first), length_type)?;
        Ok([destination, source_index, length])
    }

    /// Writes the result of table operation `op` on instruction `i` of frame `f`: the element a get
    /// reads, or the size a size or grow reports.
    fn write_table_result(
        &mut self,
        f: usize,
        i: WideInstruction,
        op: TableOp,
        first: super::Value,
        word: u64,
    ) -> Result<(), super::JsError> {
        match op {
            TableOp::Get => self.write(f, i.result_register(), super::Value::from_bits(word)),
            TableOp::Size => {
                let size = self.encode_wasm_table_size(first, Some(word))?;
                self.write(f, i.result_register(), size);
            }
            TableOp::Grow => {
                let size =
                    self.encode_wasm_table_size(first, (word != u64::MAX).then_some(word))?;
                self.write(f, i.result_register(), size);
            }
            _ => {}
        }
        Ok(())
    }
}

/// A binding register's environment slot, which a callout can name.
fn binding_slot(state: &AnalysisState, register: Option<u16>, registers: u16) -> Option<u32> {
    match state.get(register?, registers)? {
        Slot::Binding(slot) if slot <= u32::from(u16::MAX) => Some(slot),
        _ => None,
    }
}

/// A table operand: a binding of a 32-bit table.
fn table_operand(
    analysis: &Analysis<'_>,
    state: &AnalysisState,
    register: Option<u16>,
    registers: u16,
) -> Option<()> {
    let slot = binding_slot(state, register, registers)?;
    analysis.binds_table32(slot).then_some(())
}

/// A word operand: an `I32` value.
fn word_operand(state: &AnalysisState, register: Option<u16>, registers: u16) -> Option<()> {
    (value_kind(state.get(register?, registers)?)? == Kind::I32).then_some(())
}

/// A reference operand: a `Reference` value.
fn reference_operand(state: &AnalysisState, register: Option<u16>, registers: u16) -> Option<()> {
    (value_kind(state.get(register?, registers)?)? == Kind::Reference).then_some(())
}

impl Analysis<'_> {
    /// Checks a table or segment step: its table is a 32-bit table binding and its segment a
    /// binding, its words are `I32`, its reference an `I64` word, and `memory.init`'s memory is
    /// the function's memory register, which the step reads (`Step::reads_memory`). A step is
    /// admitted only with callouts, which every operation makes.
    pub(crate) fn transfer_table(
        &self,
        function: &Function,
        instruction: WideInstruction,
        state: &mut AnalysisState,
        op: TableOp,
        memory: (Option<u16>, Option<u32>),
    ) -> Option<()> {
        self.callouts.then_some(())?;
        let registers = function.registers;
        let (_, memory_slot) = memory;
        let (first, second) = op.bindings(instruction);
        let words = op.words(instruction);
        match op {
            TableOp::SegmentDrop => Some(()),
            TableOp::Copy | TableOp::Init | TableOp::MemoryInit => self.transfer_segment_op(
                state,
                (instruction, op),
                (first, second, words),
                (registers, memory_slot),
            ),
            _ => self.transfer_element_op(state, (instruction, op), first, words, registers),
        }
    }

    /// Checks the element operations: a table, then the words and the reference each one reads
    /// and the result it writes.
    fn transfer_element_op(
        &self,
        state: &mut AnalysisState,
        (instruction, op): (WideInstruction, TableOp),
        first: Option<u16>,
        words: [Option<u16>; 3],
        registers: u16,
    ) -> Option<()> {
        table_operand(self, state, first, registers)?;
        match op {
            TableOp::Size => state.set(instruction.a(), registers, Slot::Value(Kind::I32)),
            TableOp::Get => {
                word_operand(state, words[0], registers)?;
                state.set(instruction.a(), registers, Slot::Value(Kind::Reference))
            }
            TableOp::Set => {
                word_operand(state, words[0], registers)?;
                reference_operand(state, op.value(instruction), registers)
            }
            TableOp::Grow => {
                word_operand(state, words[0], registers)?;
                reference_operand(state, op.value(instruction), registers)?;
                state.set(instruction.a(), registers, Slot::Value(Kind::I32))
            }
            TableOp::Fill => {
                reference_operand(state, op.value(instruction), registers)?;
                word_operand(state, words[0], registers)?;
                word_operand(state, words[1], registers)
            }
            TableOp::Copy | TableOp::Init | TableOp::MemoryInit | TableOp::SegmentDrop => {
                unreachable!("segment operations are checked by `transfer_segment_op`")
            }
        }
    }

    /// Checks the segment and table-to-table operations: their tables or bindings, and their
    /// words; `memory.init` also reads its memory register.
    fn transfer_segment_op(
        &self,
        state: &mut AnalysisState,
        (instruction, op): (WideInstruction, TableOp),
        (first, second, words): (Option<u16>, Option<u16>, [Option<u16>; 3]),
        (registers, memory_slot): (u16, Option<u32>),
    ) -> Option<()> {
        match op {
            TableOp::Copy => {
                table_operand(self, state, first, registers)?;
                table_operand(self, state, second, registers)?;
                words
                    .into_iter()
                    .try_for_each(|register| word_operand(state, register, registers))
            }
            TableOp::Init => {
                table_operand(self, state, first, registers)?;
                binding_slot(state, second, registers)?;
                words
                    .into_iter()
                    .try_for_each(|register| word_operand(state, register, registers))
            }
            TableOp::MemoryInit => {
                (state.get(instruction.a(), registers) == Some(Slot::Memory)).then_some(())?;
                memory_slot?;
                binding_slot(state, first, registers)?;
                words
                    .into_iter()
                    .try_for_each(|register| word_operand(state, register, registers))
            }
            _ => unreachable!("only segment operations are checked by `transfer_segment_op`"),
        }
    }
}

impl Emitter<'_, '_> {
    /// A 32-bit word operand, zero-extended; an absent one is zero.
    fn table_word(&mut self, register: Option<u16>) -> ir::Value {
        match register {
            Some(register) => {
                let value = self.read(register, Kind::I32);
                self.zero_extend(value)
            }
            None => self.constant(Width::I64, 0),
        }
    }

    /// Lowers a table or segment step as the VM callout `table_op_callout`, whose status
    /// propagates. The step's result (a get's reference, a size or a grow) is read back from the
    /// callout's out word.
    pub(crate) fn table_op(&mut self, pc: usize, instruction: WideInstruction, op: TableOp) {
        let request = self.table_request(pc, instruction, op);
        let [w0, w1, w2] = op.words(instruction);
        let a = self.table_word(w0);
        let b = self.table_word(w1);
        let c = self.table_word(w2);
        let value = match op.value(instruction) {
            Some(register) => self.read(register, Kind::Reference),
            None => self.constant(Width::I64, 0),
        };
        let context = self.body.core.context;
        let slot = self
            .body
            .core
            .builder
            .create_sized_stack_slot(ir::StackSlotData::new(
                ir::StackSlotKind::ExplicitSlot,
                WORD,
                WORD.trailing_zeros() as u8,
            ));
        let out = self.slot_address(slot, 0);
        let request = self.constant(Width::I64, request as i64);
        let target = crate::compiled::slow_paths::EngineSlowPath::TableOp;
        // The callout runs the table's operation, which may run JS (a grow's or fill's
        // conversions), so the frame's references are held across it.
        let roots = self.root();
        let status = self.call_leaf(target, &[context, request, a, b, c, value, out]);
        self.unroot(roots);
        self.propagate(status);
        let result = self.load_word(Width::I64, MemFlagsData::trusted(), out, 0);
        self.write_callout_result(instruction, op, result);
    }

    /// The request word of table operation `op` at `pc`: its tag, and the environment slots of
    /// its bindings.
    fn table_request(&self, pc: usize, instruction: WideInstruction, op: TableOp) -> u64 {
        let first = match op {
            TableOp::SegmentDrop => instruction.imm() as u64,
            _ => match self.plan.operand(pc) {
                Slot::Binding(slot) => u64::from(slot),
                _ => unreachable!("planned table operations name a binding"),
            },
        };
        let second = match self.plan.seconds[pc] {
            Some(Slot::Binding(slot)) => u64::from(slot),
            _ => 0,
        };
        op.tag() | (first << REQUEST_IMM_SHIFT) | (second << REQUEST_SECOND_SHIFT)
    }

    /// Writes the callout's result word `result` of `op` to instruction `instruction`'s result: a
    /// get's reference, or a size or grow as an `I32`.
    fn write_callout_result(&mut self, instruction: WideInstruction, op: TableOp, result: ir::Value) {
        match op {
            TableOp::Get => self.write(instruction.a(), Kind::Reference, result),
            TableOp::Size | TableOp::Grow => {
                let wrapped = self.convert(Conversion::WrapI64, result);
                self.write(instruction.a(), Kind::I32, wrapped);
            }
            _ => {}
        }
    }
}
