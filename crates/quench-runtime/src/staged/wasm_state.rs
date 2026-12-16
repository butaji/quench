//! The Wasm instance's state as staged rows (`Decoder::WasmState`): a global's load and store, and
//! the fill of a register window with one constant. The global's cell is the VM's: the frame loads
//! and stores it through the instance rule (`WasmFrame::wasm_global_load`, `WasmFrame::wasm_global_store`),
//! and a binding that is no mutable global leaves the row to its miss, which raises.

use super::register_frame::WasmRep;
use crate::staged::Arenas;
use super::{Concrete, Constant, DecodeContext, Fields, Operation, Stage, Step, WasmFrame};
use crate::bytecode::{Op, Register};

/// An operation on the instance's state, with the operands its record names.
#[derive(Clone, Copy)]
pub(crate) enum WasmStateOperation {
    /// `destination = global bound in binding` (`WasmGlobalGet`).
    GlobalGet {
        destination: Register,
        binding: Register,
    },
    /// The global bound in `binding` `= source` (`WasmGlobalSet`).
    GlobalSet { source: Register, binding: Register },
    /// Every register of the window from `base`, `count` of them, `= constant` (`WasmFillRegisters`).
    Fill {
        constant: Constant,
        base: Register,
        count: u16,
    },
    /// `destination = slot of the running instance` (`WasmInstanceBinding`): the instance's slot
    /// the frame reads, which a memory binding's view update leaves to its hand handler.
    InstanceBinding { destination: Register, slot: u32 },
}

impl WasmStateOperation {
    /// The operation `instruction` denotes, from its record's fields; a fill's constant is the
    /// record's constant index, read through `context` (or the lane's own constant).
    pub(crate) fn decode<F: Fields>(instruction: F, context: DecodeContext<'_>) -> Option<Self> {
        Some(match instruction.op() {
            Op::WasmGlobalGet => Self::GlobalGet {
                destination: instruction.result_register(),
                binding: instruction.register_b(),
            },
            Op::WasmGlobalSet => Self::GlobalSet {
                source: instruction.register_a(),
                binding: instruction.register_b(),
            },
            Op::WasmInstanceBinding => Self::InstanceBinding {
                destination: instruction.result_register(),
                slot: instruction.wide().imm(),
            },
            Op::WasmFillRegisters => {
                let window = instruction.wide().register_window();
                Self::Fill {
                    constant: instruction.constant(context)?,
                    base: window.base,
                    count: window.count,
                }
            }
            _ => return None,
        })
    }
}

impl<W, P> Operation<W, P> {
    /// The instance-state operation `instruction` denotes (`Decoder::WasmState`).
    pub fn decode_wasm_state<F: Fields>(
        instruction: F,
        context: DecodeContext<'_>,
    ) -> Option<Self> {
        WasmStateOperation::decode(instruction, context).map(Self::WasmState)
    }
}

/// The instance-binding row `destination = slot of the running instance`, run as its step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn step_instance_binding_of<F: WasmFrame<Concrete<Arenas>>>(
    stage: &mut Concrete<Arenas>,
    frame: &mut F,
    destination: Register,
    slot: u32,
) -> Step<u64, F::Control> {
    step(
        stage,
        frame,
        WasmStateOperation::InstanceBinding { destination, slot },
    )
}

/// Run `operation` on `frame`: its value, or `Unresolved` where the frame leaves it. A global store
/// answers the word it stored; a fill answers the constant it wrote.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step<F: WasmFrame<Concrete<Arenas>>>(
    stage: &mut Concrete<Arenas>,
    frame: &mut F,
    operation: WasmStateOperation,
) -> Step<u64, F::Control> {
    match operation {
        WasmStateOperation::GlobalGet {
            destination,
            binding,
        } => global_get_step(stage, frame, destination, binding),
        WasmStateOperation::GlobalSet { source, binding } => {
            global_set_step(stage, frame, source, binding)
        }
        WasmStateOperation::Fill {
            constant,
            base,
            count,
        } => fill_step(stage, frame, constant, base, count),
        WasmStateOperation::InstanceBinding { destination, slot } => {
            instance_binding_step(stage, frame, destination, slot)
        }
    }
}

/// `destination =` the value of the global bound in `binding`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn global_get_step<F: WasmFrame<Concrete<Arenas>>>(
    stage: &mut Concrete<Arenas>,
    frame: &mut F,
    destination: Register,
    binding: Register,
) -> Step<u64, F::Control> {
    let Some(binding) = frame.wasm_read(stage, binding, WasmRep::Tagged) else {
        return Step::Unresolved;
    };
    stage.heap_read();
    let Some(word) = frame.wasm_global_load(stage, binding) else {
        return Step::Unresolved;
    };
    match frame.wasm_write(stage, destination, word, WasmRep::Tagged) {
        Some(tagged) => Step::Value(tagged),
        None => Step::Unresolved,
    }
}

/// The global bound in `binding` `= source`, answering the stored word.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn global_set_step<F: WasmFrame<Concrete<Arenas>>>(
    stage: &mut Concrete<Arenas>,
    frame: &mut F,
    source: Register,
    binding: Register,
) -> Step<u64, F::Control> {
    let Some(binding) = frame.wasm_read(stage, binding, WasmRep::Tagged) else {
        return Step::Unresolved;
    };
    let Some(value) = frame.wasm_read(stage, source, WasmRep::Tagged) else {
        return Step::Unresolved;
    };
    stage.heap_write();
    match frame.wasm_global_store(stage, binding, value) {
        Some(()) => Step::Value(value),
        None => Step::Unresolved,
    }
}

/// Every register of the window from `base`, `count` of them, `= constant`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn fill_step<F: WasmFrame<Concrete<Arenas>>>(
    stage: &mut Concrete<Arenas>,
    frame: &mut F,
    constant: Constant,
    base: Register,
    count: u16,
) -> Step<u64, F::Control> {
    let (word, fact) = frame.constant(stage, constant);
    for register in (base.raw()..base.raw() + count).map(Register::from_raw) {
        frame.write(stage, register, word, fact);
    }
    Step::Value(word)
}

/// `destination =` the running instance's slot `slot`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn instance_binding_step<F: WasmFrame<Concrete<Arenas>>>(
    stage: &mut Concrete<Arenas>,
    frame: &mut F,
    destination: Register,
    slot: u32,
) -> Step<u64, F::Control> {
    stage.heap_read();
    let Some(word) = frame.wasm_instance_slot(stage, slot) else {
        return Step::Unresolved;
    };
    match frame.wasm_write(stage, destination, word, WasmRep::Tagged) {
        Some(tagged) => Step::Value(tagged),
        None => Step::Unresolved,
    }
}
