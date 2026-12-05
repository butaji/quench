//! Error records and the calls a handler protects (`unwind`): `new Error`'s record, the ReferenceError of an unbound
//! read, and the protected call whose landing takes the thrown error.

use super::super::{heap, host, ops, print};
use super::*;

impl Emitter<'_, '_> {
    /// `new Error(message)` (`heap::construct`): an error record (`unwind::ERROR_WORDS`): its class word, then its
    /// message's bytes and length, which the text rows build from the message's pieces (`print::Sink::Text`).
    pub(in crate::aot::residual) fn failure(
        &mut self,
        pc: usize,
        state: &[Val],
        intrinsic: Intrinsic,
        window: RegisterWindow,
    ) -> Result<ir::Value, String> {
        let name = ops::INTRINSICS
            .iter()
            .find(|(_, row)| *row == intrinsic)
            .map(|(name, _)| *name)
            .ok_or("an intrinsic with no name")?;
        let class = host::unwind::ERROR_NAMES
            .iter()
            .position(|error| *error == name)
            .ok_or_else(|| format!("a construction of {name}"))?;
        let message = match window.count {
            0 => None,
            _ => Some(kinds::register(state, window.base)?),
        };
        let (bytes, length) = match message {
            None | Some(Val::Undefined) => {
                let none = code::constant(self.b, self.module.pointer, 0);
                (none, none)
            }
            Some(kind) => self.message_text(window.base, &kind)?,
        };
        Ok(self.error_record(pc, class, bytes, length))
    }

    /// The bytes and length word of an error's message `kind` in the register at `base`: the text rows print the
    /// message between `TextBegin` and `TextEnd`, which return its bytes.
    fn message_text(
        &mut self,
        base: Register,
        kind: &Val,
    ) -> Result<(ir::Value, ir::Value), String> {
        self.edge_call(Edge::TextBegin, &[]);
        print::print(self, print::Sink::Text, usize::from(base), kind)?;
        let length_at = self.length_slot();
        let bytes = self.edge_call(Edge::TextEnd, &[length_at])[0];
        Ok((
            bytes,
            code::slot_word(self.b, self.module.pointer, length_at),
        ))
    }

    /// The ReferenceError a read of the unbound name `atom` raises (`kinds::unbound`): its message is the engine's,
    /// "`name` is not defined".
    pub(super) fn reference_error(&mut self, pc: usize, atom: u32) -> Result<ir::Value, String> {
        let name = self
            .module
            .program
            .atoms
            .get(atom as usize)
            .ok_or("a name past the atoms")?;
        let message = format!("{name} is not defined");
        let pointer = self.module.pointer;
        let length = code::constant(self.b, pointer, message.len() as i64);
        let bytes = self.data.address(self.b, message.into_bytes(), pointer);
        Ok(self.error_record(pc, host::unwind::REFERENCE_ERROR, bytes, length))
    }

    /// An error record of class word `class` (`unwind::ERROR_NAMES`) and the message of `length` bytes at `bytes`,
    /// allocated at `pc`.
    pub(in crate::aot::residual) fn error_record(
        &mut self,
        pc: usize,
        class: usize,
        bytes: ir::Value,
        length: ir::Value,
    ) -> ir::Value {
        let pointer = self.module.pointer;
        let words = host::unwind::ERROR_WORDS;
        let record = self.allocate(pc, words * heap::FIELD_BYTES, words);
        let class = code::constant(self.b, pointer, class as i64);
        for (word, value) in [class, bytes, length].into_iter().enumerate() {
            quench_layers::engine::closed::field_write(
                self.b,
                record,
                sealed::Place::word(word, sealed::Held::Word),
                value,
            );
        }
        record
    }

    /// A call a handler protects: Cranelift's `try_call`, whose call site names the handler's landing in the site
    /// table (`unwind`), which takes the error the throw passes and goes to the handler (`Emitter::catch`). The call's
    /// results, where it returns.
    pub(in crate::aot::residual) fn protected_call(
        &mut self,
        callee: ir::FuncRef,
        arguments: &[ir::Value],
        handler: quench_runtime::bytecode::Handler,
    ) -> Result<Vec<ir::Value>, String> {
        let (landing, normal) =
            code::protected_call(self.b, callee, arguments, self.module.pointer);
        let error = self.b.block_params(landing)[0];
        self.catch(self.at, handler, error)?;
        self.b.switch_to_block(normal);
        Ok(self.b.block_params(normal).to_vec())
    }
}
