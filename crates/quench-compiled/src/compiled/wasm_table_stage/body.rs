//! The calls of compiled bodies from Cranelift code: the body an entry table or an indirect row
//! names, called with its arguments in this instance's context, and its result read back.

use super::*;
use crate::compiled::{BODY_CALL_CONV, internal_signature};

impl Emitter<'_, '_> {
    /// The body at index `entry` of the code table at `table`; a function without one leaves
    /// for `slow`.
    pub fn entry_body(
        &mut self,
        table: ir::Value,
        entry: ir::Value,
        slow: ir::Block,
    ) -> quench_runtime::staged::machine::CallTarget<ir::Value> {
        let size = self.constant(Width::I64, size_of::<usize>() as i64);
        let offset = self.operate(Binary::Multiply, Width::I64, entry, size);
        let slot = self.operate(Binary::Add, Width::I64, table, offset);
        self.present_body(slot, 0, slow)
    }

    /// The compiled body at `base` plus `offset`, which the code table or a row names: its block
    /// is entered when it has one, else the call leaves for `slow`.
    pub(super) fn present_body(
        &mut self,
        base: ir::Value,
        offset: i32,
        slow: ir::Block,
    ) -> quench_runtime::staged::machine::CallTarget<ir::Value> {
        let body = self.entry_target(quench_runtime::staged::machine::Staged::hand_emit(),
            crate::compiled::slow_paths::EngineEntry::WasmTableBody,
            MemFlagsData::trusted(),
            base,
            offset,
        );
        let none = self.constant(Width::I64, 0);
        let compiled = self.operate(Binary::NotEqual, Width::I64, body.word(), none);
        let enter = self.body.core.builder.create_block();
        self.branch_if(quench_runtime::staged::machine::Staged::hand_emit(), compiled, (enter, &[]), (slow, &[]));
        self.enter(enter);
        body
    }

    /// The call of `body` with the arguments the call spilled and the memory arguments the
    /// callee takes: its status, the result stored through `out`.
    pub fn call_body(
        &mut self,
        body: quench_runtime::staged::machine::CallTarget<ir::Value>,
        signature: &quench_runtime::WasmSignature,
        (args, out): (ir::Value, ir::Value),
        (base, length): (ir::Value, Option<ir::Value>),
    ) -> ir::Value {
        let values: Vec<ir::Value> = signature
            .params
            .iter()
            .enumerate()
            .map(|(offset, ty)| {
                let raw = self.load_word_at(args, offset);
                match Kind::of(*ty).expect("planned") {
                    Kind::I32 => self.convert(Conversion::WrapI64, raw),
                    Kind::I64 | Kind::Reference => raw,
                }
            })
            .collect();
        let (status, bits) = self.call_body_values(body, signature, &values, (base, length));
        if !signature.results.is_empty() {
            self.store_word(quench_runtime::staged::machine::Staged::hand_emit(), MemFlagsData::trusted(), bits, out, 0);
        }
        status
    }

    /// The call of `body` with `arguments`, each of its parameter's kind, and the memory
    /// arguments the callee takes: its status and its result as a word of bits (0 for none).
    pub(super) fn call_body_values(
        &mut self,
        body: quench_runtime::staged::machine::CallTarget<ir::Value>,
        signature: &quench_runtime::WasmSignature,
        values: &[ir::Value],
        (base, length): (ir::Value, Option<ir::Value>),
    ) -> (ir::Value, ir::Value) {
        let arguments = self.body_arguments(values, (base, length));
        let callee = internal_signature(
            self.memory,
            &signature.params,
            signature.results.first().copied(),
            BODY_CALL_CONV,
        );
        let callee = self.body.core.builder.import_signature(callee);
        let roots = self.root();
        let results = self.call_signature(quench_runtime::staged::machine::Staged::hand_emit(), callee, body, &arguments);
        self.unroot(roots);
        let bits = match signature.results.first() {
            Some(result) => match Kind::of(*result).expect("planned") {
                Kind::I32 => self.convert(Conversion::ExtendI32Unsigned, results[1]),
                Kind::I64 | Kind::Reference => results[1],
            },
            None => self.constant(Width::I64, 0),
        };
        (results[0], bits)
    }

    /// The arguments of a body: the context, the memory arguments it takes, then `values`.
    fn body_arguments(
        &self,
        values: &[ir::Value],
        (base, length): (ir::Value, Option<ir::Value>),
    ) -> Vec<ir::Value> {
        let mut arguments = vec![self.body.core.context];
        if self.memory.base {
            arguments.push(base);
        }
        arguments.extend(length);
        arguments.extend_from_slice(values);
        arguments
    }

    /// The native tail call of `body` with `values`: a `return_call_indirect` (no roots, as `tail_known`).
    pub(super) fn tail_body_values(
        &mut self,
        body: quench_runtime::staged::machine::CallTarget<ir::Value>,
        signature: &quench_runtime::WasmSignature,
        values: &[ir::Value],
        (base, length): (ir::Value, Option<ir::Value>),
    ) {
        let arguments = self.body_arguments(values, (base, length));
        let callee = internal_signature(
            self.memory,
            &signature.params,
            signature.results.first().copied(),
            BODY_CALL_CONV,
        );
        let callee = self.body.core.builder.import_signature(callee);
        self.interrupt_safepoint();
        self.tail_call_indirect(quench_runtime::staged::machine::Staged::hand_emit(), callee, body, &arguments);
    }
}
