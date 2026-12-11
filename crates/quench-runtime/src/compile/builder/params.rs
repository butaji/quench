//! Promotes uncaptured fixed parameters and body locals of `ProgramBuilder` functions into
//! registers (`Function::local_registers`) before rewrites and numeric lowering.

use super::*;
use crate::bytecode::{
    FieldLayout, HIDDEN_PARAMETER_PREFIX, ImmediateLayout, InstructionField, LocalRegister,
    NO_OPTIONAL_REGISTER, Operand, OperandKind, ThrownValueSlot, WideInstruction,
};

const ARGUMENTS_ATOM_TEXT: &str = "arguments";

/// Promotes eligible uncaptured locals and fixed parameters across all functions in the program.
pub(super) fn promote_builder_locals(functions: &mut [BcFunction], atoms: &CompilerAtoms<'_>) {
    for function in functions {
        promote_function_locals(function, atoms);
    }
}

fn promote_function_locals(function: &mut BcFunction, atoms: &CompilerAtoms<'_>) {
    if !function_eligible(function) {
        return;
    }
    let slots = eligible_local_slots(function, atoms);
    let Ok(shift) = u16::try_from(slots.len()) else {
        return;
    };
    if shift == 0
        || usize::from(function.registers) + usize::from(shift) > usize::from(u16::MAX)
    {
        return;
    }
    let mut slot_to_reg = vec![None; usize::from(function.locals)];
    let mut entries = Vec::with_capacity(slots.len());
    for (reg_idx, &slot) in slots.iter().enumerate() {
        let reg = reg_idx as u16;
        slot_to_reg[usize::from(slot)] = Some(reg);
        entries.push(LocalRegister {
            local: slot,
            register: reg,
        });
    }
    rewrite_function_code(function, &slot_to_reg, shift);
    finish_promoted_metadata(function, entries, shift);
}

fn function_eligible(function: &BcFunction) -> bool {
    function.parent.is_some()
        && !function.rest
        && function.locals > 0
        && function.simple_parameters
        && function_layout_eligible(function)
}

fn function_layout_eligible(function: &BcFunction) -> bool {
    function.binding_sites.is_empty()
        && function.local_registers.is_empty()
        && function.parameter_registers.is_none()
        && !function.derived_constructor
        && !(function.class_initializer && !function.is_arrow)
        && !function.inherited_with_scope
        && function.environment_clones.is_empty()
        && (!any_makes_closure(function) || function.selective_capture_slots.is_some())
}

fn any_makes_closure(function: &BcFunction) -> bool {
    function
        .instructions()
        .any(|instruction| instruction.op().makes_closure())
}

fn eligible_local_slots(function: &BcFunction, atoms: &CompilerAtoms<'_>) -> Vec<u16> {
    let mut by_name_atoms: Vec<u32> = function
        .instructions()
        .filter(|inst| inst.op().traits().has(Traits::BY_NAME_ACCESS))
        .map(|inst| inst.atom_index())
        .collect();
    by_name_atoms.sort_unstable();
    let handler_slots: Vec<u16> = collect_handler_slots(function);
    let limit = if any_makes_closure(function) {
        function.params
    } else {
        function.locals
    };
    (0..limit)
        .filter(|&slot| slot_eligible(function, atoms, slot, &by_name_atoms, &handler_slots))
        .collect()
}

fn collect_handler_slots(function: &BcFunction) -> Vec<u16> {
    let mut out = Vec::new();
    for handler in &function.handlers {
        if let Some(ThrownValueSlot::Local(slot)) = handler.slot {
            out.push(slot);
        }
        if let Some(ret_slot) = handler.return_slot {
            out.push(ret_slot);
        }
    }
    out.sort_unstable();
    out
}

fn slot_eligible(
    function: &BcFunction,
    atoms: &CompilerAtoms<'_>,
    slot: u16,
    by_name_atoms: &[u32],
    handler_slots: &[u16],
) -> bool {
    let Some(&atom) = function.local_atoms.get(usize::from(slot)) else {
        return false;
    };
    let captured = function
        .selective_capture_slots
        .as_ref()
        .is_some_and(|slots| slots.binary_search(&slot).is_ok());
    let name = atoms.get(atom as usize);
    let is_param = slot < function.params;
    let safe_name = name.is_some_and(|s| {
        s != ARGUMENTS_ATOM_TEXT
            && (!s.starts_with('\0') || (is_param && s.starts_with(HIDDEN_PARAMETER_PREFIX)))
    });
    !captured
        && safe_name
        && Some(slot) != function.self_binding_slot
        && Some(slot) != function.arguments_slot
        && !function.lexical_atoms.contains(&atom)
        && by_name_atoms.binary_search(&atom).is_err()
        && handler_slots.binary_search(&slot).is_err()
}

fn rewrite_function_code(function: &mut BcFunction, slot_to_reg: &[Option<u16>], shift: u16) {
    let old_code = std::mem::take(&mut function.code);
    let mut new_wide = Vec::new();
    let mut new_code = Vec::with_capacity(old_code.len());
    for packed in old_code {
        let wide = function.widened(packed);
        let rewritten = rewrite_one_instruction(wide, slot_to_reg, shift);
        let next = Instr::try_new(
            rewritten.op(),
            rewritten.a(),
            rewritten.b(),
            rewritten.c(),
            rewritten.imm(),
        )
        .unwrap_or_else(|| {
            new_wide.push(rewritten);
            Instr::wide(new_wide.len() - 1).expect("wide index fits domain")
        });
        new_code.push(next);
    }
    function.code = new_code;
    function.wide = new_wide;
}

fn rewrite_one_instruction(
    wide: WideInstruction,
    slot_to_reg: &[Option<u16>],
    shift: u16,
) -> WideInstruction {
    let op = wide.op();
    if op == Op::LoadLocal
        && let Some(Some(reg)) = slot_to_reg.get(wide.local_slot()).copied()
    {
        return WideInstruction::new(Op::Move, wide.a() + shift, reg, 0, 0);
    }
    if op == Op::StoreLocal
        && let Some(Some(reg)) = slot_to_reg.get(wide.local_slot()).copied()
    {
        return WideInstruction::new(Op::Move, reg, wide.a() + shift, 0, 0);
    }
    shift_instruction(wide, shift)
}

fn shift_instruction(wide: WideInstruction, shift: u16) -> WideInstruction {
    let op = wide.op();
    let a = shift_field(op, InstructionField::A, wide.a(), shift);
    let b = shift_field(op, InstructionField::B, wide.b(), shift);
    let c = shift_field(op, InstructionField::C, wide.c(), shift);
    let imm = if crate::staged::calls(op) {
        let raw = wide.imm();
        ImmediateLayout::call_immediate(
            ImmediateLayout::call_window_base(raw) + shift,
            ImmediateLayout::argument_count(raw),
            ImmediateLayout::direct_eval(raw),
            ImmediateLayout::parameter_eval(raw),
        )
    } else {
        wide.imm()
    };
    WideInstruction::new(op, a, b, c, imm)
}

fn shift_field(op: Op, field: InstructionField, raw: u16, shift: u16) -> u16 {
    match op.field_layout(field) {
        FieldLayout::ResultRegister
        | FieldLayout::Register
        | FieldLayout::WriteRegister
        | FieldLayout::ReadWriteRegister
        | FieldLayout::RegisterWindowBase => raw + shift,
        FieldLayout::OptionalRegister | FieldLayout::OptionalReadRegister
            if raw != NO_OPTIONAL_REGISTER =>
        {
            raw + shift
        }
        FieldLayout::FieldBase => FieldBase(raw)
            .register_index()
            .map_or(raw, |reg| FieldBase::register(reg + shift).0),
        FieldLayout::Operand | FieldLayout::NumericIndexOperand => {
            let operand = Operand(raw);
            if operand.kind() == Some(OperandKind::Register) {
                Operand::register(operand.payload() + shift).0
            } else {
                raw
            }
        }
        _ => raw,
    }
}

fn finish_promoted_metadata(
    function: &mut BcFunction,
    entries: Vec<LocalRegister>,
    shift: u16,
) {
    function.registers += shift;
    function.undefined_register = function.undefined_register.map(|reg| reg + shift);
    for handler in function.handlers.iter_mut() {
        if let Some(ThrownValueSlot::Register(reg)) = handler.slot {
            handler.slot = Some(ThrownValueSlot::Register(reg + shift));
        }
    }
    function.local_registers = entries.into();
}
