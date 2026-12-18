//! Register views the Wasm analysis derives: widths, view types and the facts at each bytecode position.

use super::*;
pub(super) use quench_emit::types::{Kind, scalar_ir};


/// The Value of a Wasm word `bits` of type `ty`, as the callout ABI carries it: an i32 from its
/// low word, a 64-bit number boxed where its payload does not fit, and a reference as its Value
/// bits (`WasmValue` has no reference word; `encode_wasm_value` gives the reference's Value).
pub(super) fn wasm_word_value(vm: &mut Vm, ty: quench_runtime::WasmType, bits: u64) -> Value {
    match Kind::of(ty) {
        Some(Kind::Reference) => Value::from_bits(bits),
        Some(Kind::I32) => vm.encode_wasm_value(quench_runtime::WasmValue::from_bits(
            ty,
            u64::from(bits as u32),
        )),
        _ => vm.encode_wasm_value(quench_runtime::WasmValue::from_bits(ty, bits)),
    }
}

/// The views of a register's value, integer and float per width, in the
/// order of a register's variables.
pub(super) const VIEW_TYPES: [quench_runtime::WasmType; 4] = [
    quench_runtime::WasmType::I32,
    quench_runtime::WasmType::I64,
    quench_runtime::WasmType::F32,
    quench_runtime::WasmType::F64,
];

/// The variable index of a register's view as Wasm type `ty`.
pub(super) fn view(ty: quench_runtime::WasmType) -> usize {
    VIEW_TYPES
        .iter()
        .position(|candidate| *candidate == ty)
        .expect("compiled values are numeric scalars")
}

/// The machine type of a register's view. Unsigned address offsets stay extended
/// across loop parameters: Cranelift elides extension of x64 arithmetic results,
/// but not loop parameters. Signed arithmetic stays i32 and widens at consumers,
/// so loop-carried values do not require a sign extension on every definition.
pub(super) fn view_ir(ty: quench_runtime::WasmType, extension: Int32Extension) -> ir::Type {
    match ty {
        quench_runtime::WasmType::I32 if extension == Int32Extension::Zero => types::I64,
        _ => scalar_ir(ty),
    }
}


/// The type of the other view of the same bits.
pub(super) fn counterpart(ty: quench_runtime::WasmType) -> quench_runtime::WasmType {
    match ty {
        quench_runtime::WasmType::I32 => quench_runtime::WasmType::F32,
        quench_runtime::WasmType::I64 => quench_runtime::WasmType::F64,
        quench_runtime::WasmType::F32 => quench_runtime::WasmType::I32,
        quench_runtime::WasmType::F64 => quench_runtime::WasmType::I64,
        _ => unreachable!("compiled values are numeric scalars"),
    }
}

/// Bitmask per register recording which `F32`/`F64` views reachable Wasm instructions ever read.
pub(super) fn float_read_views(
    function: &Function,
    plan: &Plan,
    instructions: &[WideInstruction],
) -> Vec<u8> {
    let count = usize::from(function.registers).saturating_add(usize::from(function.locals));
    let mut mask = vec![0u8; count];
    for (pc, instruction) in instructions.iter().copied().enumerate() {
        if plan.reachable(pc)
            && let Some(step) = Step::of(instruction.op(), instruction.imm())
        {
            mark_float_step(step, instruction, &mut mask);
        }
    }
    mask
}

fn mark_float_step(step: Step, instruction: WideInstruction, mask: &mut Vec<u8>) {
    use quench_runtime::WasmType::{F32, F64};
    use quench_runtime::staged::wasm_memory::Memory;
    let mut mark = |register: Register, ty: quench_runtime::WasmType| {
        if matches!(ty, F32 | F64) {
            let index = register.index();
            if mask.len() <= index {
                mask.resize(index + 1, 0);
            }
            mask[index] |= 1u8 << view(ty);
        }
    };
    match step {
        Step::Numeric(op) => {
            let ty = op.operand_type();
            let (left, right) = op.reads(instruction);
            mark(left, ty);
            if let Some(right) = right {
                mark(right, ty);
            }
        }
        Step::Memory(Memory::Store(access)) => mark(instruction.register_a(), access.ty),
        _ => {}
    }
}

/// What a register holds at an instruction, as the analysis derives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Value(Kind),
    /// An unsigned memory32 index plus a validated memory32 offset, without wrapping.
    /// Moves preserve this proof; arithmetic and mixed joins discard it.
    Memory32Address,
    /// A 128-bit SIMD value. Only SIMD instructions, moves and vector accesses read it, so
    /// it never meets a call, a return or a scalar view (`Emitter::vector`).
    Vector,
    /// An instance binding: the environment slot it was loaded from.
    Binding(u32),
    /// The function's memory binding; only direct accesses read it.
    Memory,
    /// A reference to imported function `index`; only a call reads it.
    Import(u32),
    /// An indirect table call, with its table binding and expected type.
    IndirectReference {
        signature: u32,
        table: u32,
    },
    /// Paths disagree; no compiled instruction may read it.
    Conflict,
}

impl Slot {
    #[quench_macros::test_visible]
    pub(super) const DEFAULT: Self = Self::Value(Kind::I32);

    #[quench_macros::test_visible]
    pub(super) fn join(self, other: Self) -> Self {
        match (self, other) {
            (a, b) if a == b => a,
            (Self::Memory32Address, Self::Value(Kind::I64))
            | (Self::Value(Kind::I64), Self::Memory32Address) => Self::Value(Kind::I64),
            _ => Self::Conflict,
        }
    }
}

/// Register facts at one bytecode position. Most Wasm temporaries have the
/// default i32 representation, so retaining a full `registers`-sized vector
/// at every reachable instruction wastes memory. This stores only deviations
/// from that default; joins apply the same `Slot` lattice to every register.
#[derive(Clone, Debug)]
#[quench_macros::test_visible]
pub(super) struct AnalysisState {
    pub(super) slots: Vec<(Register, Slot)>,
}

impl AnalysisState {
    #[quench_macros::test_visible]
    pub(super) fn new() -> Self {
        Self { slots: Vec::new() }
    }

    #[quench_macros::test_visible]
    pub(super) fn get(&self, register: Register, registers: u16) -> Option<Slot> {
        if register.raw() >= registers {
            return None;
        }
        Some(
            self.slots
                .binary_search_by_key(&register, |(index, _)| *index)
                .map(|index| self.slots[index].1)
                .unwrap_or(Slot::DEFAULT),
        )
    }

    #[quench_macros::test_visible]
    pub(super) fn set(&mut self, register: Register, registers: u16, slot: Slot) -> Option<()> {
        if register.raw() >= registers {
            return None;
        }
        match self
            .slots
            .binary_search_by_key(&register, |(index, _)| *index)
        {
            Ok(index) if slot == Slot::DEFAULT => {
                self.slots.remove(index);
            }
            Ok(index) => self.slots[index].1 = slot,
            Err(index) if slot != Slot::DEFAULT => {
                self.slots.insert(index, (register, slot));
            }
            Err(_) => {}
        }
        Some(())
    }

    #[quench_macros::test_visible]
    pub(super) fn join_from(&mut self, incoming: &Self) -> bool {
        let mut joined = Vec::with_capacity(self.slots.len() + incoming.slots.len());
        let (mut left, mut right) = (0, 0);
        while left < self.slots.len() || right < incoming.slots.len() {
            let left_index = self.slots.get(left).map(|(index, _)| *index);
            let right_index = incoming.slots.get(right).map(|(index, _)| *index);
            let register = match (left_index, right_index) {
                (Some(a), Some(b)) => a.min(b),
                (Some(a), None) => a,
                (None, Some(b)) => b,
                (None, None) => unreachable!(),
            };
            let current = if left_index == Some(register) {
                let slot = self.slots[left].1;
                left += 1;
                slot
            } else {
                Slot::DEFAULT
            };
            let other = if right_index == Some(register) {
                let slot = incoming.slots[right].1;
                right += 1;
                slot
            } else {
                Slot::DEFAULT
            };
            let slot = current.join(other);
            if slot != Slot::DEFAULT {
                joined.push((register, slot));
            }
        }
        let changed = joined != self.slots;
        self.slots = joined;
        changed
    }
}
