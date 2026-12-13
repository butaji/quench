//! The native calls of an indirect call's row: its compiled body called in this instance, or, in
//! another instance, through that instance's record (`foreign_call`).

use super::*;
use crate::compiled::CONTEXT_INSTANCE;

impl Emitter<'_, '_> {
    /// The native calls of the row: when it holds the `expected` id, a call of its function in
    /// this instance (the running context's) or in another (the instance's record), each jumping
    /// to `done` with its status; any other row, or a function without a body, leaves for `slow`.
    /// With `native_tail`, the local call is a `return_call_indirect` that does not reach `done`.
    pub(super) fn native_calls(
        &mut self,
        words: ir::Value,
        row: ir::Value,
        (instruction, signature, expected): (
            WideInstruction,
            &quench_runtime::WasmSignature,
            CanonicalSignature,
        ),
        (slow, done): (ir::Block, ir::Block),
        native_tail: bool,
    ) {
        let checked = self.checked_row_of(row);
        let (address, id) = self.row_address(words, row, checked);
        let wanted = self.constant(Width::I32, expected.word() as i64);
        let same_signature = self.operate(Binary::Equal, Width::I32, id, wanted);
        let builder = &mut self.body.core.builder;
        let (resolve, local, foreign) = (
            builder.create_block(),
            builder.create_block(),
            builder.create_block(),
        );
        self.branch_if(quench_runtime::staged::machine::Staged::hand_emit(), same_signature, (resolve, &[]), (slow, &[]));
        self.enter(resolve);
        let body = self.present_body(address, TableTarget::BODY, slow);
        self.native_instance_call(
            (address, body),
            (instruction, signature),
            (local, foreign),
            (slow, done),
            native_tail,
        );
    }

    /// The call of the row's body in the instance it names: the running one (`local`), or another
    /// through its record (`foreign`).
    fn native_instance_call(
        &mut self,
        (address, body): (
            ir::Value,
            quench_runtime::staged::machine::CallTarget<ir::Value>,
        ),
        (instruction, signature): (WideInstruction, &quench_runtime::WasmSignature),
        (local, foreign): (ir::Block, ir::Block),
        (slow, done): (ir::Block, ir::Block),
        native_tail: bool,
    ) {
        let context = self.body.core.context;
        let flags = MemFlagsData::trusted();
        let instance = self.load_word(quench_runtime::staged::machine::Staged::hand_emit(), Width::I64, flags, address, TableTarget::INSTANCE);
        // At each use, like `table_words`: not a value living across the loop's calls.
        let running = self.load_word(quench_runtime::staged::machine::Staged::hand_emit(), Width::I64, flags, context, CONTEXT_INSTANCE);
        let mine = self.operate(Binary::Equal, Width::I64, instance, running);
        self.branch_if(quench_runtime::staged::machine::Staged::hand_emit(), mine, (local, &[]), (foreign, &[]));
        self.native_local_call(local, body, instruction, signature, done, native_tail);
        self.native_foreign_call(
            foreign,
            instance,
            address,
            instruction,
            signature,
            (slow, done),
        );
    }

    /// The planned row of the call's target, when that target was checked in this block and
    /// names `row`: its address and id are then read, not loaded again.
    fn checked_row_of(&mut self, row: ir::Value) -> Option<CheckedRow> {
        let block = self.body.core.builder.current_block();
        self.checked_row.take().filter(|checked| {
            checked.block.is_some() && checked.block == block && checked.index == row
        })
    }

    /// The row's address and signature word: the planned `checked` row, or the row `words` and
    /// `row` name.
    fn row_address(
        &mut self,
        words: ir::Value,
        row: ir::Value,
        checked: Option<CheckedRow>,
    ) -> (ir::Value, ir::Value) {
        let flags = MemFlagsData::trusted();
        let (address, id) = match checked {
            Some(checked) => (checked.address, checked.id),
            None => {
                let address = self.table_row(words, row);
                (
                    address,
                    self.load_word(quench_runtime::staged::machine::Staged::hand_emit(), Width::I32, flags, address, TableTarget::SIGNATURE),
                )
            }
        };
        (address, id)
    }

    /// The call of a body in this instance: the row's compiled body, with its arguments read from
    /// the call window (`native_tail`: a tail call).
    fn native_local_call(
        &mut self,
        local: ir::Block,
        body: quench_runtime::staged::machine::CallTarget<ir::Value>,
        instruction: WideInstruction,
        signature: &quench_runtime::WasmSignature,
        done: ir::Block,
        native_tail: bool,
    ) {
        self.enter(local);
        let window = instruction.call_window();
        let arguments: Vec<ir::Value> = signature
            .params
            .iter()
            .enumerate()
            .map(|(offset, ty)| {
                self.read(window.base + offset as u16, Kind::of(*ty).expect("planned"))
            })
            .collect();
        if native_tail {
            let length = self.passed_length();
            self.tail_body_values(body, signature, &arguments, (self.base, length));
        } else {
            let length = self.passed_length();
            let (status, bits) =
                self.call_body_values(body, signature, &arguments, (self.base, length));
            self.goto(quench_runtime::staged::machine::Staged::hand_emit(), done, &[status, bits]);
        }
    }

    /// The call of a row's entry in another instance, switched to through its foreign call.
    fn native_foreign_call(
        &mut self,
        foreign: ir::Block,
        instance: ir::Value,
        address: ir::Value,
        instruction: WideInstruction,
        signature: &quench_runtime::WasmSignature,
        (slow, done): (ir::Block, ir::Block),
    ) {
        self.body.core.builder.set_cold_block(foreign);
        self.enter(foreign);
        let flags = MemFlagsData::trusted();
        let entry = self.load_word(quench_runtime::staged::machine::Staged::hand_emit(), Width::I32, flags, address, TableTarget::ENTRY);
        let entry = self.convert(Conversion::ExtendI32Unsigned, entry);
        let buffers = self.spill_arguments(instruction, signature);
        let switched = self.body.core.builder.create_block();
        self.body
            .core
            .builder
            .append_block_param(switched, types::I64);
        self.foreign_call(instance, entry, signature, buffers, (slow, switched));
        self.body.core.builder.set_cold_block(switched);
        self.enter(switched);
        let status = self.body.core.builder.block_params(switched)[0];
        let bits = self.result_bits(signature, buffers.1);
        self.goto(quench_runtime::staged::machine::Staged::hand_emit(), done, &[status, bits]);
    }
}
