//! A function's record as the encoder writes it: its names and signature, its scope, registers,
//! code and handlers, and the memos a lowered record carries.

use super::*;

fn write_eval_binding(out: &mut BinaryWriter, binding: &EvalBinding) {
    out.atom(binding.atom);
    match binding.location {
        EvalBindingLocation::Local(slot) => {
            out.u8(EVAL_BINDING_LOCAL);
            out.u16(slot);
        }
        EvalBindingLocation::Capture { depth, slot } => {
            out.u8(EVAL_BINDING_CAPTURE);
            out.u16(depth);
            out.u16(slot);
        }
    }
    out.u16(binding.with_depth);
    out.u8(binding.kind as u8);
    out.u8(binding.declaration as u8);
}

/// A base class constructor's leading constant fields (`Function::constant_fields`): their
/// count, then each field's atom and its primitive's tag, with the number's bits or the string's
/// atom after the tags that carry one.
fn write_constant_fields(out: &mut BinaryWriter, fields: &[crate::bytecode::ConstantField]) {
    out.u32(fields.len() as u32);
    for field in fields {
        out.atom(field.atom);
        use crate::bytecode::FieldConstant;
        let tag = match field.value {
            FieldConstant::Undefined => ConstantFieldTag::Undefined,
            FieldConstant::Null => ConstantFieldTag::Null,
            FieldConstant::Boolean(false) => ConstantFieldTag::False,
            FieldConstant::Boolean(true) => ConstantFieldTag::True,
            FieldConstant::Number(_) => ConstantFieldTag::Number,
            FieldConstant::String(_) => ConstantFieldTag::String,
        };
        out.u8(tag.binary_tag());
        match field.value {
            FieldConstant::Number(number) => out.u64(number.to_bits()),
            FieldConstant::String(atom) => out.atom(atom),
            _ => {}
        }
    }
}

/// A list of atoms: their count, then each atom under the encoding's id.
fn write_atoms(out: &mut BinaryWriter, atoms: &[u32]) {
    out.u32(atoms.len() as u32);
    for atom in atoms {
        out.atom(*atom);
    }
}

/// A function's record, which `read_function` decodes, with the projection of its plain local
/// slots (`Function::plain_local_slots`) that the interpreter memoizes on first call and its
/// `derived_facts`: a decoder sets the memos instead of running the analyses again in every
/// process.
pub(super) fn write_function(
    out: &mut BinaryWriter,
    function: &Function,
    superinstructions: &[Superinstruction],
    derived_facts: u32,
) {
    write_function_names(out, function);
    out.u16(function.self_binding_slot.unwrap_or(u16::MAX));
    if !out.packed {
        out.u8(u8::from(function.source_span.is_some()));
        if let Some(span) = function.source_span {
            out.u32(span.start);
            out.u32(span.end);
        }
    }
    out.u16(function.params);
    if !out.packed {
        out.u16(function.length);
    }
    write_function_signature(out, function);
    write_function_frame(out, function);
    write_function_scope(out, function);
    write_function_code(out, function);
    write_function_memos(out, function, superinstructions, derived_facts);
}

/// The names a record leaves out of a packed one: its parent, name, inferred name and whether it
/// is an arrow (`unpack_unlowered`). The inferred name is at `RECORD_INFERRED_NAME_AT`.
fn write_function_names(out: &mut BinaryWriter, function: &Function) {
    if out.packed {
        return;
    }
    let start = out.bytes.len();
    out.option_u32(function.parent);
    out.option_atom(function.name);
    debug_assert!(out.bytes.len() - start == RECORD_INFERRED_NAME_AT);
    out.option_atom(function.inferred_name);
    out.u8(u8::from(function.kind.is_arrow()));
}

/// A function's parameter end, parameter atoms and declared parameters, and its flags, which
/// `read_function` reads in this order.
fn write_function_signature(out: &mut BinaryWriter, function: &Function) {
    out.u32(function.parameter_end_pc);
    write_atoms(out, &function.parameter_atoms);
    out.u32(function.declared_parameters().len() as u32);
    for declared in function.declared_parameters() {
        out.u16(*declared);
    }
    out.u8(u8::from(function.rest));
    out.u8(u8::from(function.kind.is_async()));
    out.u8(u8::from(function.kind.is_generator()));
    out.u8(u8::from(function.kind.is_class_constructor()));
    out.u8(u8::from(function.kind.derived()));
    out.option_u32(function.instance_initializer());
    write_constant_fields(out, &function.constant_fields);
    out.option_atom(function.super_home_atom);
    out.u8(u8::from(function.kind.constructible()));
    out.u8(u8::from(function.kind.in_class_initializer()));
    out.u8(u8::from(function.prototype_unobservable));
    out.u8(u8::from(function.parameter_eval_arguments_error));
    out.u8(
        (u8::from(function.unaliased_arguments) * UNALIASED_ARGUMENTS_BIT)
            | (u8::from(function.rest_alias) * REST_ALIAS_BIT),
    );
    out.u8(u8::from(function.simple_parameters));
    out.u8(u8::from(function.strict));
}

/// The frame a function's activation takes: its arguments slot, its locals and environment, and
/// the bindings its environment clones and name lookups carry.
fn write_function_frame(out: &mut BinaryWriter, function: &Function) {
    out.u16(function.arguments_slot.unwrap_or(u16::MAX));
    out.u16(function.locals);
    write_atoms(out, &function.local_atoms);
    out.u32(function.local_registers.len() as u32);
    for local_register in &function.local_registers {
        out.u16(local_register.local);
        out.u16(local_register.register);
    }
    write_atoms(out, &function.environment_atoms);
    // A packed record's bindings stay beside it, shared with its scope (`PackedUnlowered`).
    let name_bindings = if out.packed {
        Vec::new()
    } else {
        function.name_bindings.resolved()
    };
    out.u32(name_bindings.len() as u32);
    for binding in &name_bindings {
        write_eval_binding(out, binding);
    }
    function.environment_clones.write(out);
    match &function.selective_capture_slots {
        Some(slots) => {
            out.u8(1);
            out.u16s(slots);
        }
        None => out.u8(0),
    }
    out.u16s(&function.declared_functions);
    out.u16s(&function.declared_captures);
    out.u8(u8::from(function.inherited_with_scope));
}

/// The lexical and global declarations a function's scope holds, and its binding sites.
fn write_function_scope(out: &mut BinaryWriter, function: &Function) {
    write_atoms(out, &function.lexical_atoms);
    write_atoms(out, function.global_lexical_atoms());
    write_atoms(out, function.global_var_atoms());
    write_atoms(out, function.global_function_atoms());
    write_atoms(out, function.global_annex_b_var_atoms());
    write_atoms(out, function.global_immutable_atoms());
    out.u32(function.binding_sites.len() as u32);
    for site in &function.binding_sites {
        out.u32(site.resume_pc);
        out.u32(site.bindings.len() as u32);
        for binding in &site.bindings {
            write_eval_binding(out, binding);
        }
    }
}

/// A function's registers, dispatch class and register roots, and its undefined and parameter
/// registers and initial register.
fn write_function_registers(out: &mut BinaryWriter, function: &Function) {
    out.u16(function.registers);
    if !out.packed {
        out.u8(function.dispatch as u8);
    }
    out.u8(u8::from(function.register_roots.covered()));
    out.u16(function.undefined_register.unwrap_or(NO_UNDEFINED_REGISTER));
    out.u16(
        function
            .parameter_registers
            .unwrap_or(NO_PARAMETER_REGISTERS),
    );
    out.u8(function.initial_register as u8);
}

/// A function's registers, its code and wide code, its handlers and its source positions.
fn write_function_code(out: &mut BinaryWriter, function: &Function) {
    write_function_registers(out, function);
    out.u32(function.code.len() as u32);
    for instruction in &function.code {
        out.instruction(
            instruction.op(),
            instruction.a(),
            instruction.b(),
            instruction.c(),
            instruction.imm(),
        );
    }
    out.u32(function.wide.len() as u32);
    for instruction in &function.wide {
        out.instruction(
            instruction.op(),
            instruction.a(),
            instruction.b(),
            instruction.c(),
            instruction.imm(),
        );
    }
    out.u32(function.handlers.len() as u32);
    for handler in &function.handlers {
        write_handler(out, handler);
    }
    out.source_positions(&function.source_positions);
}

/// One exception handler: its range, target, thrown-value slot and return target.
fn write_handler(out: &mut BinaryWriter, handler: &Handler) {
    out.u32(handler.start);
    out.u32(handler.end);
    out.u32(handler.target);
    let (kind, slot) = match handler.slot {
        None => (THROWN_VALUE_DISCARDED, u16::MAX),
        Some(crate::bytecode::ThrownValueSlot::Local(slot)) => (THROWN_VALUE_IN_LOCAL, slot),
        Some(crate::bytecode::ThrownValueSlot::Register(register)) => {
            (THROWN_VALUE_IN_REGISTER, register)
        }
    };
    out.u8(kind);
    out.u16(slot);
    out.u32(handler.return_target.unwrap_or(u32::MAX));
    out.u16(handler.return_slot.unwrap_or(u16::MAX));
    out.u16(handler.with_depth);
}

/// The memos a lowered record carries: the plain local slots and the derived facts. An
/// unlowered record derives them once it is lowered, so it writes none.
fn write_function_memos(
    out: &mut BinaryWriter,
    function: &Function,
    superinstructions: &[Superinstruction],
    derived_facts: u32,
) {
    if out.packed || out.unlowered {
        return;
    }
    let computed;
    let plain: &[u64] = match function.plain_locals.get() {
        Some(words) => &words[..],
        None => {
            computed = function.plain_local_slots(superinstructions);
            computed.words()
        }
    };
    for byte in 0..usize::from(function.locals).div_ceil(u8::BITS as usize) {
        let word = plain[byte / size_of::<u64>()];
        out.u8((word >> (byte % size_of::<u64>() * u8::BITS as usize)) as u8);
    }
    out.u32(derived_facts);
}

/// The header a decoder keeps for a function whose record stays encoded (`FunctionHeader`).
pub(super) fn write_function_header(
    out: &mut BinaryWriter,
    header: &crate::bytecode::FunctionHeader,
) {
    out.option_u32(header.parent);
    out.option_atom(header.name);
    out.option_atom(header.inferred_name);
    out.u8(u8::from(header.source_span.is_some()));
    if let Some(span) = header.source_span {
        out.u32(span.start);
        out.u32(span.end);
    }
    out.u16(header.length);
    out.u8(header.dispatch as u8);
    for flag in [
        header.kind.is_arrow(),
        header.kind.is_async(),
        header.kind.is_generator(),
        header.kind.is_class_constructor(),
        header.kind.constructible(),
        header.prototype_unobservable,
        header.inherited_with_scope,
    ] {
        out.u8(u8::from(flag));
    }
}
