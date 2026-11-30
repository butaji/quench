//! The readline host rows in a residual function: `createInterface` needs no state (the
//! interface is the process's own stdin/stdout), `question` writes its prompt and returns the
//! line the host read, and `close` ends the interface.
use super::emit::{Emitter, Held};
use super::kinds::{self, HostFunction, Val};
use super::lower::Edge;
use quench_runtime::bytecode::WideInstruction;
use quench_runtime::cranelift_codegen::ir::{self, InstBuilder, MemFlagsData, types};

/// The bytes of the length `question` writes the line's length into.
const LENGTH_BYTES: u32 = 8;
/// The alignment of that slot as a power of two: a 64-bit word.
const LENGTH_ALIGN_SHIFT: u8 = 3;

impl Emitter<'_, '_> {
    /// A call of a host function the readline namespace exports.
    pub(super) fn host_call(&mut self, state: &[Val], instruction: WideInstruction, function: HostFunction) -> Result<Held, String> {
        match function {
            HostFunction::ReadlineCreateInterface => Ok(Held::Known),
            HostFunction::ReadlineQuestion => self.question(state, instruction),
            HostFunction::ReadlineClose => {
                self.edge_call(Edge::ReadlineClose, &[]);
                Ok(Held::Known)
            }
            other => Err(format!("a host call of {other:?} this projection does not emit")),
        }
    }

    /// `question(prompt)`: the host writes the prompt and answers with the line it read.
    fn question(&mut self, state: &[Val], instruction: WideInstruction) -> Result<Held, String> {
        let window = instruction.call_window();
        let prompt = if window.count > 0 { kinds::register(state, window.base)? } else { Val::Undefined };
        let pointer = self.module.pointer;
        let Val::Text(text) = prompt else { return Err(format!("a question prompt of {prompt:?}")) };
        let bytes = self.data.address(self.b, text.as_bytes().to_vec(), pointer);
        let length = self.b.ins().iconst(types::I64, text.len() as i64);
        let slot = self.b.create_sized_stack_slot(ir::StackSlotData::new(ir::StackSlotKind::ExplicitSlot, LENGTH_BYTES, LENGTH_ALIGN_SHIFT));
        let out = self.b.ins().stack_addr(pointer, slot, 0);
        let line = self.edge_call(Edge::ReadlineQuestion, &[bytes, length, out])[0];
        let length = self.b.ins().load(pointer, MemFlagsData::trusted(), out, 0);
        Ok(Held::Bytes(line, length))
    }
}
