//! The environment of the function the program enters once, its module body: its slots have one instance each
//! (the solve's `Bindings::once`), so their lifetime is the program's and each is a static cell of the image's data,
//! one word per slot, in the representation every value it holds shares. The body's own environment reads and
//! stores and its closures' captures of them are reads and writes of that cell. A slot whose values the build holds
//! whole keeps no word.
use super::homes;
use super::module::Module;
use super::objects::held_of;
use quench_layers::engine::NativeData;
use quench_layers::engine::closed::{Rep, SlotAt};
use quench_layers::engine::closed_code::ir;
use quench_runtime::staged::closed_numbers::{Absent, absent_bytes};
use quench_runtime::bytecode::{Register, WideInstruction};
use quench_runtime::staged::sealed::{Held, Place};
use quench_runtime::staged::Operation;

/// Bytes of one cell.
const CELL_BYTES: usize = 8;

/// The static cells of the module body's environment: each slot's representation, by slot.
#[derive(Default)]
pub(super) struct Statics {
    reps: Vec<Option<Rep>>,
}

/// An access of a module-body slot an instruction makes: the slot, and the register it reads or defines.
enum Access {
    Read(u16, Register),
    Write(u16, Register),
}

/// The module-body slot access `instruction` of function `index` makes, where it makes one.
fn access(module: &Module<'_>, index: u32, instruction: WideInstruction) -> Option<Access> {
    let own = index == module.entry;
    let captured = |depth: u16| owner(module, index, depth) == Some(module.entry);
    match Operation::<(), ()>::decode(instruction, module.context)? {
        Operation::LoadEnvLocal { destination, slot } if own => Some(Access::Read(slot, destination)),
        Operation::StoreEnvLocal { source, slot, .. } if own => Some(Access::Write(slot, source)),
        Operation::LoadCapture { destination, depth, slot, root: false } if captured(depth) => {
            Some(Access::Read(slot, destination))
        }
        Operation::StoreCapture { source, depth, slot } if captured(depth) => Some(Access::Write(slot, source)),
        _ => None,
    }
}

/// The function whose environment a capture `depth` scopes out of function `index` reads.
fn owner(module: &Module<'_>, index: u32, depth: u16) -> Option<u32> {
    (0..=depth).try_fold(index, |at, _| module.program.function(at as usize).parent)
}

impl Statics {
    /// The cells of every module-body slot a reached access reads or writes.
    pub(super) fn of(module: &Module<'_>) -> Result<Self, String> {
        let mut statics = Self::default();
        for (index, solved) in module.solved.iter().enumerate() {
            let Some(solved) = solved else { continue };
            let code: Vec<WideInstruction> = module.program.function(index).instructions().collect();
            for (pc, &instruction) in code.iter().enumerate() {
                let Some(access) = access(module, index as u32, instruction) else { continue };
                let (slot, frame, register) = match access {
                    Access::Read(slot, register) => (slot, solved.before.get(pc + 1), register),
                    Access::Write(slot, register) => (slot, solved.before.get(pc), register),
                };
                let Some(Some(frame)) = frame else { continue };
                let rep = homes::rep_of(&*module.stage(), frame.slots[usize::from(register)])
                    .map_err(|why| format!("function {index}: pc {pc} module slot {slot}: {why}"))?;
                let at = usize::from(slot);
                if statics.reps.len() <= at {
                    statics.reps.resize(at + 1, None);
                }
                statics.reps[at] = homes::join(statics.reps[at], rep)?;
            }
        }
        Ok(statics)
    }

    /// The image's data of the cells: a word per slot, `undefined`'s in a word cell.
    pub(super) fn data(&self) -> Option<NativeData> {
        if self.reps.is_empty() {
            return None;
        }
        let bytes = self
            .reps
            .iter()
            .flat_map(|rep| match rep.and_then(held_of) {
                Some(Held::Word) => absent_bytes(Absent::Undefined),
                _ => [0; CELL_BYTES],
            })
            .collect();
        Some(NativeData {
            name: "quench_module_slots".to_owned(),
            bytes,
            alignment: CELL_BYTES as u64,
            writable: true,
            function_addresses: Vec::new(),
            data_addresses: Vec::new(),
        })
    }

    /// Whether `instruction` of function `index` accesses a module-body slot.
    pub(super) fn touches(module: &Module<'_>, index: u32, instruction: WideInstruction) -> bool {
        access(module, index, instruction).is_some()
    }

    /// The plan of the module-body slot access `instruction` of function `index` makes, its cells at `cells`, and
    /// the representation of the value it writes; `None` where it makes none.
    pub(super) fn plan(
        &self,
        module: &Module<'_>,
        (index, instruction): (u32, WideInstruction),
        (cells, written): (ir::Value, impl Fn(Register) -> Option<Rep>),
    ) -> Option<SlotAt> {
        let (slot, value) = match access(module, index, instruction)? {
            Access::Read(slot, _) => (slot, None),
            Access::Write(slot, register) => (slot, Some(register)),
        };
        let Some(held) = self.reps.get(usize::from(slot)).copied().flatten().and_then(held_of) else {
            return Some(SlotAt::Known);
        };
        let widen = held != Held::Int32 && value.and_then(&written) == Some(Rep::Int32);
        Some(SlotAt::Sealed {
            record: cells,
            links: 0,
            place: Place::word(usize::from(slot), held),
            widen,
        })
    }
}
