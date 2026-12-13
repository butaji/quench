//! The Wasm tier's indirect calls: the primitives of `WasmTable` as Cranelift code over the
//! table's mirror, which the VM publishes as words (`CallContext::table_words`), and the call
//! through a row's function. The target's checks are the staged rule
//! (`staged::wasm_call::indirect_target`), emitted: the bound, the null id and the id compare
//! trap in the interpreter's order; an id that is not the expected one is the VM's to relate.
//! A call goes through the row natively where the row names a function this artifact compiled,
//! in this instance or, switching the context to the instance's record
//! (`wasm_instance_switch`), in another; every other target (a host function, code not
//! compiled, a memory the call cannot be made across) goes through the VM's callout.

use super::wasm_call_stage::is_tail_call;
use super::wasm_stage::infallible;
use super::{
    Analysis, CONTEXT_CALL_REFERENCE, CONTEXT_CALL_REFERENCE_DIAGNOSTIC, CONTEXT_TABLE_WORDS,
    CallContext, Emitter, Kind, Slot, Vm, invariant,
};
use cranelift_codegen::ir::{self, MemFlagsData, types};
use quench_runtime::bytecode::WideInstruction;
use quench_runtime::staged::machine::{MachineAccess, MachineFlow, MachineStage, MachineTail};
use quench_runtime::staged::wasm::Width;
use quench_runtime::staged::wasm_call::{WasmTable, indirect_target};
use quench_runtime::tier_surface::{TableTarget, TableWords};
use quench_runtime::wasm::CanonicalSignature;
use quench_runtime::wasm::conversion::ScalarConversionOperator as Conversion;
use quench_runtime::wasm::integer::I64BinaryOperator as Binary;

mod body;
mod native;
/// The table an indirect target is being emitted for: the address of its published words, its
/// binding and the type the call expects.
mod spill;

#[derive(Clone, Copy)]
pub struct IndirectSite {
    words: ir::Value,
    table: u32,
    signature_index: u32,
}

/// The row an indirect target checked: its element index (the target's value), the row's
/// address and its signature id, each defined before the checks' branches. A call emitted in
/// the block the target ended in (only moves of its arguments between: anything that could
/// change the table also branches) reads them instead of loading them again.
#[derive(Clone, Copy)]
pub struct CheckedRow {
    block: Option<ir::Block>,
    index: ir::Value,
    address: ir::Value,
    id: ir::Value,
}

/// Whether the element at `index` of the table at binding `table` satisfies the type
/// `expected` (a type index of the program) although its id is not the expected one: a subtype,
/// or a host function whose signature the VM compares. A reference the VM cannot compare does
/// not satisfy it.
pub(super) unsafe extern "C" fn compiled_table_accepts(
    context: *mut CallContext,
    table: u64,
    index: u64,
    expected: u64,
) -> u64 {
    // SAFETY: compiled code passes the context of its call, whose VM is suspended in it.
    let context = unsafe { &*context };
    let vm = unsafe { &*context.vm.cast::<Vm>() };
    let binding = vm
        .heap_reads()
        .environment_slot(context.env, table as usize);
    let reference = binding.and_then(|table| vm.wasm_table_get(table, index).ok());
    let pool = vm.programs.wasm_signatures(context.program);
    let accepted = reference.zip(pool).and_then(|(reference, pool)| {
        vm.wasm_callable_matches(reference, pool, expected as u32, false)
    });
    u64::from(accepted.unwrap_or(false))
}

impl Emitter<'_, '_> {
    fn site(&self) -> IndirectSite {
        self.indirect.expect("an indirect target is being emitted")
    }

    /// Makes `block` the current one: the code that follows is its own.
    pub fn enter(&mut self, block: ir::Block) {
        self.body.core.builder.switch_to_block(block);
        self.body.core.builder.seal_block(block);
    }

    /// The address of the published words of the table at binding `table`: the instance's table
    /// area holds them, indexed by the binding.
    ///
    /// Loaded at each use, not as invariant: an invariant load is hoisted out of the loop and
    /// then lives across every call in it, taking a callee-saved register (or a spill) from the
    /// loop's own values. Two loads from the context, which stays in a register, cost no more
    /// than the spill's reload.
    fn table_words(&mut self, table: u32) -> ir::Value {
        let context = self.body.core.context;
        let flags = MemFlagsData::trusted();
        let array = self.load_word(quench_runtime::staged::machine::Staged::hand_emit(), Width::I64, flags, context, CONTEXT_TABLE_WORDS);
        let offset = (table as usize * size_of::<*const TableWords>()) as i32;
        self.load_word(quench_runtime::staged::machine::Staged::hand_emit(), Width::I64, flags, array, offset)
    }

    /// The address of the row of element `index`.
    fn table_row(&mut self, words: ir::Value, index: ir::Value) -> ir::Value {
        let base = self.load_word(quench_runtime::staged::machine::Staged::hand_emit(), Width::I64, MemFlagsData::trusted(), words, TableWords::BASE);
        let size = self.constant(Width::I64, TableTarget::SIZE);
        let offset = self.operate(Binary::Multiply, Width::I64, index, size);
        self.operate(Binary::Add, Width::I64, base, offset)
    }

    /// Lowers the target of an indirect call: the staged rule over the table, whose result,
    /// the row of the element, the call that follows reads.
    pub fn indirect_target(&mut self, pc: usize, instruction: WideInstruction) {
        let table = self.binding_slot(pc);
        let signature_index = instruction.imm();
        let expected = self
            .analysis
            .type_canonical(signature_index)
            .expect("planned");
        let words = self.table_words(table);
        self.indirect = Some(IndirectSite {
            words,
            table,
            signature_index,
        });
        let index = self.read(instruction.c(), Kind::I32);
        let index = self.convert(Conversion::ExtendI32Unsigned, index);
        self.checked_row = None;
        let (_, row) = infallible(indirect_target(self, index, expected));
        self.checked_row = self.checked_row.map(|checked| CheckedRow {
            block: self.body.core.builder.current_block(),
            ..checked
        });
        self.indirect = None;
        self.write(instruction.a(), Kind::I64, row);
    }
}

impl WasmTable for Emitter<'_, '_> {
    fn table_range_exceeds(&mut self, index: ir::Value, extent: ir::Value) -> ir::Value {
        let end = self.operate(Binary::Add, Width::I64, index, extent);
        let words = self.site().words;
        let length = self.load_word(quench_runtime::staged::machine::Staged::hand_emit(),
            Width::I64,
            MemFlagsData::trusted(),
            words,
            TableWords::LENGTH,
        );
        self.operate(Binary::GreaterUnsigned, Width::I64, end, length)
    }

    fn element_signature(&mut self, index: ir::Value) -> ir::Value {
        let row = self.table_row(self.site().words, index);
        let id = self.load_word(quench_runtime::staged::machine::Staged::hand_emit(),
            Width::I32,
            MemFlagsData::trusted(),
            row,
            TableTarget::SIGNATURE,
        );
        self.checked_row = Some(CheckedRow {
            block: None,
            index,
            address: row,
            id,
        });
        self.convert(Conversion::ExtendI32Unsigned, id)
    }

    /// The reference of an element, for the call that follows, is its row: the table keeps it.
    fn table_element(&mut self, index: ir::Value) -> ir::Value {
        index
    }

    type Row = ir::Value;

    /// The row word is the index, which the call that follows resolves through the table.
    fn element_row(&mut self, index: ir::Value) -> ir::Value {
        index
    }

    /// Reached only where the ids differ (`unless_equal`): the VM relates the element's type to
    /// the expected one and traps on a mismatch itself, so the flag is a constant and the rule's
    /// mismatch test folds away.
    fn signature_accepts(
        &mut self,
        reference: ir::Value,
        _signature: ir::Value,
        _expected: ir::Value,
    ) -> ir::Value {
        let site = self.site();
        let context = self.body.core.context;
        let table = self.constant(Width::I64, i64::from(site.table));
        let expected_type = self.constant(Width::I64, i64::from(site.signature_index));
        let target = crate::compiled::slow_paths::EngineSlowPath::TableAccepts;
        let related = self.call_leaf(quench_runtime::staged::machine::Staged::hand_emit(), target, &[context, table, reference, expected_type]);
        let related = self.convert(Conversion::WrapI64, related);
        let mismatch = self.operate_unary(
            quench_runtime::wasm::integer::I64UnaryOperator::EqualZero,
            Width::I32,
            related,
        );
        infallible(self.trap_when(mismatch, quench_runtime::WasmTrap::IndirectCallTypeMismatch));
        self.constant(Width::I32, 1)
    }

    /// Equal ids continue at once: one compare and branch. The other path, cold, runs the rule's
    /// null check and the VM's relating (`signature_accepts`), which trap themselves, so both
    /// paths join accepted with no flag joined and tested again.
    fn unless_equal(
        &mut self,
        signature: ir::Value,
        expected: ir::Value,
        otherwise: impl FnOnce(&mut Self) -> Result<ir::Value, Self::Exit>,
    ) -> Result<ir::Value, Self::Exit> {
        let equal = self.operate(Binary::Equal, Width::I64, signature, expected);
        let builder = &mut self.body.core.builder;
        let (relate, join) = (builder.create_block(), builder.create_block());
        self.branch_if(quench_runtime::staged::machine::Staged::hand_emit(), equal, (join, &[]), (relate, &[]));
        self.body.core.builder.set_cold_block(relate);
        self.enter(relate);
        otherwise(self)?;
        self.goto(quench_runtime::staged::machine::Staged::hand_emit(), join, &[]);
        self.enter(join);
        Ok(self.constant(Width::I32, 1))
    }
}

impl Analysis<'_> {
    /// The canonical id of the type `index` of the program.
    pub fn type_canonical(&self, index: u32) -> Option<CanonicalSignature> {
        self.vm
            .programs
            .wasm_signatures(self.program)?
            .type_canonical(index)
    }
}

impl Emitter<'_, '_> {
    /// Lowers a call of the row an indirect target produced: natively through the function the
    /// row names where it has one, else through the VM's callout.
    pub fn call_reference(&mut self, pc: usize, instruction: WideInstruction) {
        let Slot::IndirectReference {
            signature: signature_index,
            table,
        } = self.plan.operand(pc)
        else {
            unreachable!("planned indirect calls retain their table binding");
        };
        let (signature, expected) = self.planned_signature(signature_index);
        // The native fast path of a tail call is a `return_call_indirect`, when results agree.
        let native_tail =
            is_tail_call(instruction) && signature.results.first().copied() == self.plan.result;
        let row = self.read(instruction.b(), Kind::I64);
        let words = self.table_words(table);
        let (slow, done) = self.call_exits();
        self.native_calls(
            words,
            row,
            (instruction, &signature, expected),
            (slow, done),
            native_tail,
        );
        self.call_reference_slow(
            pc,
            (table, signature_index),
            row,
            instruction,
            &signature,
            (slow, done),
        );
        self.finish_reference_call(instruction, &signature, done);
    }

    /// The end of a reference call: `done` takes its status and the result's bits, which are
    /// propagated and stored as the call's result.
    fn finish_reference_call(
        &mut self,
        instruction: WideInstruction,
        signature: &quench_runtime::WasmSignature,
        done: ir::Block,
    ) {
        self.enter(done);
        let (status, bits) = (
            self.body.core.builder.block_params(done)[0],
            self.body.core.builder.block_params(done)[1],
        );
        self.propagate(status);
        self.take_result(instruction, signature, bits);
        self.return_if_tail(instruction);
    }

    /// The signature of the planned indirect call `index`, with its canonical id.
    fn planned_signature(&self, index: u32) -> (quench_runtime::WasmSignature, CanonicalSignature) {
        let signature = self
            .analysis
            .type_signature(index)
            .expect("planned")
            .clone();
        (
            signature,
            self.analysis.type_canonical(index).expect("planned"),
        )
    }

    /// The slow and done blocks of a reference call. `done` takes the status and the result's
    /// bits: the native call hands both on in registers, and only the cold paths spill the
    /// arguments and read the result from memory.
    fn call_exits(&mut self) -> (ir::Block, ir::Block) {
        let builder = &mut self.body.core.builder;
        let (slow, done) = (builder.create_block(), builder.create_block());
        builder.append_block_param(done, types::I64);
        builder.append_block_param(done, types::I64);
        (slow, done)
    }

    /// The slow path of a reference call: its arguments are spilled, the call goes through the VM,
    /// and `done` takes the status and the result's bits.
    fn call_reference_slow(
        &mut self,
        pc: usize,
        (table, signature_index): (u32, u32),
        row: ir::Value,
        instruction: WideInstruction,
        signature: &quench_runtime::WasmSignature,
        (slow, done): (ir::Block, ir::Block),
    ) {
        self.body.core.builder.set_cold_block(slow);
        self.enter(slow);
        let (args, out) = self.spill_arguments(instruction, signature);
        let status = self.call_through_vm(pc, table, signature_index, row, (args, out));
        let bits = self.result_bits(signature, out);
        self.goto(quench_runtime::staged::machine::Staged::hand_emit(), done, &[status, bits]);
    }
}

use super::wasm_exception_stage::WORD;
