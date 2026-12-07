//! A body's transfers: the registers each instruction reads (`uses`) and writes
//! (`definitions`), as sets over one register window (`Window`).

use super::{MethodArguments, RegisterSet};
use crate::bytecode::{
    FieldLayout, FieldLookup, FieldSite, Function, ImmediateLayout, ImmediateRole,
    InstructionField, Op, Operand, Register, Superinstruction, WideInstruction,
};

/// The registers one `RegisterSet` of a transfer or live set names: bit `n` is register
/// `first + n`. A body within the set's width has one window, `FIRST`; a wider one is solved
/// one window at a time (`windows`), each register in exactly one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Window {
    first: u32,
}

impl Window {
    pub(crate) const FIRST: Self = Self { first: 0 };

    /// Window `index`: registers `index * RegisterSet::BITS ..` up to the next window.
    pub(crate) fn of(index: usize) -> Self {
        Self {
            first: index as u32 * RegisterSet::BITS,
        }
    }

    /// The set of `register` alone; empty where the window does not hold it.
    #[inline]
    pub(super) fn bit(self, register: Register) -> RegisterSet {
        u32::from(register)
            .checked_sub(self.first)
            .map_or_else(RegisterSet::default, |bit| RegisterSet::bit(bit as usize))
    }

    /// The registers `base..base + count` that the window holds.
    pub(super) fn range(self, base: Register, count: u16) -> RegisterSet {
        let clamp = |register: u32| register.clamp(self.first, self.first + RegisterSet::BITS);
        let start = clamp(u32::from(base));
        match clamp(u32::from(base) + u32::from(count)) - start {
            0 => RegisterSet::default(),
            span => (RegisterSet::MAX >> (RegisterSet::BITS - span)) << (start - self.first),
        }
    }
}

/// Every instruction's transfers over the registers of `window`: a body past the set's width
/// is solved per window.
pub(crate) fn window_transfers(
    function: &Function,
    window: Window,
    methods: &(impl MethodArguments + ?Sized),
    fields: &[FieldSite],
    superinstructions: &[Superinstruction],
) -> Vec<(RegisterSet, RegisterSet)> {
    function
        .instructions()
        .map(|instruction| transfer_in(instruction, window, methods, fields, superinstructions))
        .collect()
}

/// One instruction's (uses, definitions) register masks, the entry `transfers` records for it.
pub fn transfer(
    instruction: WideInstruction,
    methods: &(impl MethodArguments + ?Sized),
    fields: &[FieldSite],
    superinstructions: &[Superinstruction],
) -> (RegisterSet, RegisterSet) {
    transfer_in(
        instruction,
        Window::FIRST,
        methods,
        fields,
        superinstructions,
    )
}

/// `transfer` over the registers of `window`.
fn transfer_in(
    instruction: WideInstruction,
    window: Window,
    methods: &(impl MethodArguments + ?Sized),
    fields: &[FieldSite],
    superinstructions: &[Superinstruction],
) -> (RegisterSet, RegisterSet) {
    (
        uses_in(instruction, window, methods, fields, superinstructions),
        definitions_in(instruction, window, superinstructions),
    )
}

/// The transfer of an op whose field layout alone decides it: each of A, B and C a register
/// it reads, writes or both, or a field naming no register; no register window or pair,
/// operand, field base, optional register, numeric local target, method site or
/// superinstruction (`uses`, `definitions`). Most instructions are of such ops.
#[derive(Clone, Copy)]
struct FixedTransfer {
    /// The fields, in `InstructionField::ALL` order, whose register the op reads.
    reads: [bool; 3],
    /// The fields, in that order, whose register the op writes.
    writes: [bool; 3],
    reads_result: bool,
    has_result: bool,
}

/// Whether `op`'s immediate is a packed operand pair or window, or an indexed one whose reads
/// are not fixed.
const fn has_packed_or_indexed_immediate(op: Op) -> bool {
    op.immediate_layout().packs_registers()
        || matches!(
            op.immediate_role(),
            ImmediateRole::MethodSiteIndex | ImmediateRole::SuperinstructionIndex
        )
}

impl FixedTransfer {
    /// `op`'s fixed transfer, when its layout decides one.
    const fn of(op: Op) -> Option<Self> {
        if has_packed_or_indexed_immediate(op) {
            return None;
        }
        let mut reads = [false; 3];
        let mut writes = [false; 3];
        let mut index = 0;
        while index < InstructionField::ALL.len() {
            let layout = op.field_layout(InstructionField::ALL[index]);
            match layout {
                FieldLayout::RegisterWindowBase
                | FieldLayout::Operand
                | FieldLayout::NumericIndexOperand
                | FieldLayout::FieldBase
                | FieldLayout::OptionalRegister
                | FieldLayout::OptionalReadRegister
                | FieldLayout::ConstructArguments
                | FieldLayout::NumericLocalTarget => return None,
                _ => {}
            }
            reads[index] = layout.reads_register();
            writes[index] = layout.writes_register();
            index += 1;
        }
        Some(Self {
            reads,
            writes,
            reads_result: op.result_layout().reads_result_register(),
            has_result: op.has_result_register(),
        })
    }

    /// The registers of `instruction`'s fields that `flags` marks.
    #[inline(always)]
    fn registers(instruction: WideInstruction, window: Window, flags: [bool; 3]) -> RegisterSet {
        let mut set = RegisterSet::default();
        let mut index = 0;
        while index < flags.len() {
            if flags[index] {
                set |= window.bit(instruction.field_value(InstructionField::ALL[index]));
            }
            index += 1;
        }
        set
    }

    #[inline(always)]
    fn uses(self, instruction: WideInstruction, window: Window) -> RegisterSet {
        let result = if self.reads_result {
            window.bit(instruction.result_register())
        } else {
            RegisterSet::default()
        };
        Self::registers(instruction, window, self.reads) | result
    }

    #[inline(always)]
    fn definitions(self, instruction: WideInstruction, window: Window) -> RegisterSet {
        let result = if self.has_result
            && !instruction.returns_from_frame()
            && !instruction.writes_numeric_local()
        {
            window.bit(instruction.result_register())
        } else {
            RegisterSet::default()
        };
        Self::registers(instruction, window, self.writes) | result
    }
}

/// `FixedTransfer::of` of every op, by op.
const FIXED_TRANSFERS: [Option<FixedTransfer>; Op::COUNT] = {
    let mut table = [None; Op::COUNT];
    let mut index = 0;
    while index < Op::COUNT {
        if let Some(op) = Op::from_index(index) {
            table[index] = FixedTransfer::of(op);
        }
        index += 1;
    }
    table
};

pub(crate) fn uses(
    instruction: WideInstruction,
    methods: &(impl MethodArguments + ?Sized),
    fields: &[FieldSite],
    superinstructions: &[Superinstruction],
) -> RegisterSet {
    uses_in(
        instruction,
        Window::FIRST,
        methods,
        fields,
        superinstructions,
    )
}

/// `uses` over the registers of `window`.
fn uses_in(
    instruction: WideInstruction,
    window: Window,
    methods: &(impl MethodArguments + ?Sized),
    fields: &[FieldSite],
    superinstructions: &[Superinstruction],
) -> RegisterSet {
    if let Some(fixed) = FIXED_TRANSFERS[instruction.op() as usize] {
        return fixed.uses(instruction, window);
    }
    general_uses(instruction, window, methods, fields, superinstructions)
}

/// `uses` of an instruction whose op has no `FixedTransfer`.
fn general_uses(
    instruction: WideInstruction,
    window: Window,
    methods: &(impl MethodArguments + ?Sized),
    fields: &[FieldSite],
    superinstructions: &[Superinstruction],
) -> RegisterSet {
    let field_reads = InstructionField::ALL
        .iter()
        .copied()
        .fold(RegisterSet::default(), |mask, field| {
            mask | field_uses(instruction, window, field, fields)
        });
    let result = if instruction.op().result_layout().reads_result_register() {
        window.bit(instruction.result_register())
    } else {
        RegisterSet::default()
    };
    let packed_uses = packed_operand_uses(instruction, window);
    let indexed_uses =
        indexed_operand_uses(instruction, window, methods, fields, superinstructions);
    field_reads | result | packed_uses | indexed_uses
}

/// The registers the packed immediate of `instruction` reads: its call window, or its register
/// pair.
fn packed_operand_uses(instruction: WideInstruction, window: Window) -> RegisterSet {
    match instruction.op().immediate_layout() {
        ImmediateLayout::CallWindow
        | ImmediateLayout::CallWindowWithEvalFlags
        | ImmediateLayout::SingleArgumentCallWindowWithEvalFlags => {
            let call = instruction.call_window();
            window.range(call.base, call.count)
        }
        ImmediateLayout::RegisterPair => {
            let (first, second) = instruction.register_pair();
            window.bit(first) | window.bit(second)
        }
        _ => RegisterSet::default(),
    }
}

/// The registers an indexed immediate of `instruction` reads: a method site's arguments, or the
/// reads of a superinstruction's nested instructions.
fn indexed_operand_uses(
    instruction: WideInstruction,
    window: Window,
    methods: &(impl MethodArguments + ?Sized),
    fields: &[FieldSite],
    superinstructions: &[Superinstruction],
) -> RegisterSet {
    match instruction.op().immediate_role() {
        ImmediateRole::MethodSiteIndex => method_arguments(instruction, window, methods),
        ImmediateRole::SuperinstructionIndex => superinstructions
            [instruction.superinstruction_index()]
        .wide
        .iter()
        .fold(RegisterSet::default(), |mask, &nested| {
            mask | uses_in(nested, window, methods, fields, superinstructions)
        }),
        _ => RegisterSet::default(),
    }
}

fn field_uses(
    instruction: WideInstruction,
    window: Window,
    field: InstructionField,
    fields: &[FieldSite],
) -> RegisterSet {
    let layout = instruction.op().field_layout(field);
    match layout {
        FieldLayout::RegisterWindowBase => {
            let operands = instruction.register_window();
            window.range(operands.base, operands.count)
        }
        layout if layout.reads_register() => window.bit(field_register(instruction, field)),
        layout if layout.is_operand_field() => {
            let input_operand = match field {
                InstructionField::B => instruction.operand_b(),
                InstructionField::C => instruction.operand_c(),
                InstructionField::A => return RegisterSet::default(),
            };
            operand(input_operand.0, window, fields)
        }
        FieldLayout::FieldBase => field_base(instruction, window, fields),
        FieldLayout::OptionalReadRegister => instruction
            .optional_register_b()
            .map_or_else(RegisterSet::default, |register| window.bit(register)),
        FieldLayout::ConstructArguments => match instruction.construct_arguments() {
            crate::bytecode::ConstructArguments::Registers(arguments) => {
                window.range(arguments.base, arguments.count)
            }
            crate::bytecode::ConstructArguments::Array(register) => window.bit(register),
        },
        _ => RegisterSet::default(),
    }
}

pub fn definitions(
    instruction: WideInstruction,
    superinstructions: &[Superinstruction],
) -> RegisterSet {
    definitions_in(instruction, Window::FIRST, superinstructions)
}

/// `definitions` over the registers of `window`.
fn definitions_in(
    instruction: WideInstruction,
    window: Window,
    superinstructions: &[Superinstruction],
) -> RegisterSet {
    if let Some(fixed) = FIXED_TRANSFERS[instruction.op() as usize] {
        return fixed.definitions(instruction, window);
    }
    general_definitions(instruction, window, superinstructions)
}

/// `definitions` of an instruction whose op has no `FixedTransfer`.
fn general_definitions(
    instruction: WideInstruction,
    window: Window,
    superinstructions: &[Superinstruction],
) -> RegisterSet {
    let result = if instruction.op().has_result_register()
        && !instruction.returns_from_frame()
        && !instruction.writes_numeric_local()
    {
        window.bit(instruction.result_register())
    } else {
        RegisterSet::default()
    };
    let field_writes = InstructionField::ALL
        .iter()
        .copied()
        .fold(RegisterSet::default(), |mask, field| {
            mask | field_definitions(instruction, window, field)
        });
    let packed_definitions = match instruction.op().immediate_layout() {
        ImmediateLayout::RegisterPair => {
            let (first, second) = instruction.register_pair();
            window.bit(first) | window.bit(second)
        }
        _ => RegisterSet::default(),
    };
    let indexed_definitions = match instruction.op().immediate_role() {
        ImmediateRole::SuperinstructionIndex => superinstructions
            [instruction.superinstruction_index()]
        .wide
        .iter()
        .fold(RegisterSet::default(), |mask, &nested| {
            mask | definitions_in(nested, window, superinstructions)
        }),
        _ => RegisterSet::default(),
    };
    result | field_writes | packed_definitions | indexed_definitions
}

fn field_definitions(
    instruction: WideInstruction,
    window: Window,
    field: InstructionField,
) -> RegisterSet {
    let layout = instruction.op().field_layout(field);
    match layout {
        layout if layout.writes_register() => window.bit(field_register(instruction, field)),
        FieldLayout::OptionalRegister => instruction
            .optional_register_b()
            .map_or_else(RegisterSet::default, |register| window.bit(register)),
        FieldLayout::NumericLocalTarget => instruction
            .numeric_local_store_target()
            .map_or_else(RegisterSet::default, |target| window.bit(target.register)),
        _ => RegisterSet::default(),
    }
}

fn field_register(instruction: WideInstruction, field: InstructionField) -> Register {
    instruction.field_value(field)
}

fn field_base(instruction: WideInstruction, window: Window, fields: &[FieldSite]) -> RegisterSet {
    let base = match instruction.field_lookup() {
        None => None,
        Some(FieldLookup::Site(index)) => fields.get(index).map(|site| site.base),
        Some(FieldLookup::Atom { base, .. }) => Some(base),
    };
    base.and_then(|base| base.register_index())
        .map_or_else(RegisterSet::default, |register| window.bit(register))
}

fn operand(value: u16, window: Window, fields: &[FieldSite]) -> RegisterSet {
    let operand = Operand(value);
    let register = if operand.kind() == Some(crate::bytecode::OperandKind::Field) {
        fields
            .get(operand.payload() as usize)
            .and_then(|site| site.base.register_index())
    } else {
        operand.register_index()
    };
    register.map_or_else(RegisterSet::default, |register| window.bit(register))
}

fn method_arguments(
    instruction: WideInstruction,
    window: Window,
    methods: &(impl MethodArguments + ?Sized),
) -> RegisterSet {
    methods
        .arguments(instruction.method_site_index())
        .iter()
        .fold(RegisterSet::default(), |mask, &register| {
            mask | window.bit(register)
        })
}

/// The set of `register` alone; empty past the set's width.
pub fn register_bit(register: u16) -> RegisterSet {
    Window::FIRST.bit(register)
}

#[cfg(test)]
mod tests;
