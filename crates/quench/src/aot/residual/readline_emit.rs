//! The readline host rows in a residual function: `createInterface` needs no state (the
//! interface is the process's own stdin/stdout), `question` writes its prompt and returns the
//! line the host read, and `close` ends the interface.
use super::emit::{Emitter, Held};
use super::kinds::{self, HostFunction, Piece, Val};
use super::lower::{Edge, Key};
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
            HostFunction::ReadlineHistoryJoin => self.history_join(state, instruction),
            HostFunction::TextStartsWith => self.text_starts_with(state, instruction),
            HostFunction::ReadlineSetPrompt => self.set_prompt(state, instruction),
            HostFunction::ReadlinePrompt => {
                self.edge_call(Edge::ReadlinePrompt, &[]);
                Ok(Held::Known)
            }
            other => Err(format!("a host call of {other:?} this projection does not emit")),
        }
    }

    /// `text.startsWith(prefix)`: the receiver and its first argument as runtime texts.
    fn text_starts_with(&mut self, state: &[Val], instruction: WideInstruction) -> Result<Held, String> {
        let receiver = kinds::register(state, instruction.register_c())?;
        let receiver = self.read(usize::from(instruction.register_c()), &receiver);
        let receiver = self.text_bytes(&receiver, &kinds::register(state, instruction.register_c())?)?;
        let window = instruction.call_window();
        let prefix = if window.count > 0 { kinds::register(state, window.base)? } else { Val::Undefined };
        let prefix = self.read(usize::from(window.base), &prefix);
        let prefix = self.text_bytes(&prefix, &kinds::register(state, window.base)?)?;
        let found = self.edge_call(Edge::TextStartsWith, &[receiver.0, receiver.1, prefix.0, prefix.1])[0];
        Ok(Held::Boolean(found))
    }

    /// `history.join(separator)`: the non-terminal host keeps no history, so the joined text is
    /// empty; its bytes and length are still a text the program reads.
    fn history_join(&mut self, state: &[Val], instruction: WideInstruction) -> Result<Held, String> {
        let window = instruction.call_window();
        let separator = if window.count > 0 { kinds::register(state, window.base)? } else { Val::Undefined };
        let pointer = self.module.pointer;
        let (bytes, length) = match &separator {
            Val::Text(text) => (self.data.address(self.b, text.as_bytes().to_vec(), pointer), self.b.ins().iconst(types::I64, text.len() as i64)),
            Val::Undefined => (self.data.address(self.b, Vec::new(), pointer), self.b.ins().iconst(types::I64, 0)),
            other => return Err(format!("a history join of {other:?}")),
        };
        let slot = self.b.create_sized_stack_slot(ir::StackSlotData::new(ir::StackSlotKind::ExplicitSlot, LENGTH_BYTES, LENGTH_ALIGN_SHIFT));
        let out = self.b.ins().stack_addr(pointer, slot, 0);
        let joined = self.edge_call(Edge::ReadlineHistoryJoin, &[bytes, length, out])[0];
        let length = self.b.ins().load(pointer, MemFlagsData::trusted(), out, 0);
        Ok(Held::Bytes(joined, length))
    }

    /// `setPrompt(prompt)`: the host's prompt buffer becomes the string's pieces.
    fn set_prompt(&mut self, state: &[Val], instruction: WideInstruction) -> Result<Held, String> {
        let window = instruction.call_window();
        let prompt = if window.count > 0 { kinds::register(state, window.base)? } else { Val::Undefined };
        self.edge_call(Edge::ReadlinePromptClear, &[]);
        self.append_prompt(prompt)?;
        Ok(Held::Known)
    }

    /// Appends `prompt`'s pieces to the host's prompt buffer: known text from the data section,
    /// a line or argument's bytes from the variables a `+`/template captured.
    fn append_prompt(&mut self, prompt: Val) -> Result<(), String> {
        match prompt {
            Val::Text(text) => self.append_prompt_text(&text),
            Val::Concat(pieces) => {
                for piece in pieces.iter() {
                    match piece {
                        Piece::Text(text) => self.append_prompt_text(text)?,
                        Piece::Value { pc, side, kind: Val::Line | Val::Argument } => {
                            let bytes = self.piece(Key::PieceBytes(*pc, *side));
                            let length = self.piece(Key::PieceLength(*pc, *side));
                            self.edge_call(Edge::ReadlinePromptText, &[bytes, length]);
                        }
                        Piece::Value { kind, .. } => return Err(format!("a prompt piece of {kind:?}")),
                    }
                }
                Ok(())
            }
            other => Err(format!("a prompt of {other:?}")),
        }
    }

    fn append_prompt_text(&mut self, text: &str) -> Result<(), String> {
        let pointer = self.module.pointer;
        let bytes = self.data.address(self.b, text.as_bytes().to_vec(), pointer);
        let length = self.b.ins().iconst(types::I64, text.len() as i64);
        self.edge_call(Edge::ReadlinePromptText, &[bytes, length]);
        Ok(())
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
