//! The image's writable module slots in a residual function (`emit`): the entry's environment
//! slots a listener reads at runtime. A caller's frame is not the listener's, so the entry
//! stores such a slot into a writable record of the image's data and the listener loads it
//! from there; every other capture is a constant the build knows whole.
use super::emit::{Emitter, Held};
use super::kinds::{self, Val};
use quench_runtime::cranelift_codegen::ir::{types, InstBuilder, MemFlagsData};
use quench_runtime::bytecode::WideInstruction;

/// The bytes from a module slot's start to the length of the line it holds: its second word.
const SLOT_LENGTH_OFFSET: i32 = super::heap::FIELD_BYTES as i32;

impl Emitter<'_, '_> {
    /// A store of an environment local: the frame's own variable, and the image's module slot
    /// where a listener captures it at runtime.
    pub(super) fn store_env_local(&mut self, state: &[Val], instruction: WideInstruction) -> Result<(), String> {
        let kind = kinds::register(state, instruction.register_a())?;
        let held = self.read(usize::from(instruction.register_a()), &kind);
        self.write(self.registers + instruction.local_slot(), &kind, held);
        if let Some(Some(record)) = self.module.captured.get(instruction.local_slot()).copied() {
            self.write_module_slot(record, &kind, held);
        }
        Ok(())
    }

    /// Fills the entry's module slot `record` with `held`, of kind `kind`: the bytes of a line
    /// and their length, a pointer, a boolean, or a number of its rank.
    pub(super) fn write_module_slot(&mut self, record: u32, kind: &Val, held: Held) {
        let address = self.data.record(self.b, record, self.module.pointer);
        match (kind, held) {
            (Val::Line | Val::Argument, Held::Bytes(bytes, length)) => {
                self.b.ins().store(MemFlagsData::trusted(), bytes, address, 0);
                self.b.ins().store(MemFlagsData::trusted(), length, address, SLOT_LENGTH_OFFSET);
            }
            (kind, Held::Number(value, from)) => {
                let Some(rank) = kind.rank() else { return };
                let value = self.widen(value, from, rank);
                self.b.ins().store(MemFlagsData::trusted(), value, address, 0);
            }
            (kind, Held::Pointer(value)) if kind.is_pointer() => {
                self.b.ins().store(MemFlagsData::trusted(), value, address, 0);
            }
            (Val::Boolean, Held::Boolean(value)) => {
                self.b.ins().store(MemFlagsData::trusted(), value, address, 0);
            }
            _ => {}
        }
    }

    /// A capture a listener reads at runtime: the entry's module slot `record`, of the kind the
    /// load has. A constant capture (a closure, a text, a host object) is the build's own, and
    /// a runtime one from any other frame is outside the subset.
    pub(super) fn load_capture(&mut self, pc: usize, _state: &[Val], instruction: WideInstruction) -> Result<Held, String> {
        let kind = self.after(pc)?[usize::from(instruction.result_register())].clone();
        if kind.rank().is_none() && !kind.is_pointer() && kind != Val::Boolean && !matches!(kind, Val::Line | Val::Argument) {
            return Ok(Held::Known);
        }
        let parent = self.module.analysis.facts.parents.get(self.index as usize).copied().flatten();
        if instruction.capture_depth() != 0 || parent != Some(self.module.analysis.entry) {
            return Err(format!("a capture of {kind:?} at depth {}", instruction.capture_depth()));
        }
        let Some(Some(record)) = self.module.captured.get(usize::from(instruction.capture_slot())).copied() else {
            return Err(format!("a capture of {kind:?} no store fills"));
        };
        let pointer = self.module.pointer;
        let address = self.data.record(self.b, record, pointer);
        Ok(match kind {
            Val::Line | Val::Argument => {
                let bytes = self.b.ins().load(pointer, MemFlagsData::trusted(), address, 0);
                let length = self.b.ins().load(pointer, MemFlagsData::trusted(), address, SLOT_LENGTH_OFFSET);
                Held::Bytes(bytes, length)
            }
            kind if kind.is_pointer() => Held::Pointer(self.b.ins().load(pointer, MemFlagsData::trusted(), address, 0)),
            Val::Boolean => Held::Boolean(self.b.ins().load(types::I8, MemFlagsData::trusted(), address, 0)),
            kind => {
                let rank = kind.rank().ok_or("a capture of no value")?;
                Held::Number(self.b.ins().load(super::lower::rank_type(rank), MemFlagsData::trusted(), address, 0), rank)
            }
        })
    }

}
