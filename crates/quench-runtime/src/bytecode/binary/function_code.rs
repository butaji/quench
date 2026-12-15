//! A function's body as the decoder reads it: its registers, code, handlers and source positions.

use super::*;

/// The registers, code, handlers and source positions of a function.
pub(super) struct Body {
    pub(super) registers: u16,
    pub(super) dispatch: DispatchClass,
    pub(super) register_roots: crate::bytecode::RegisterRoots,
    pub(super) undefined_register: Option<Register>,
    pub(super) parameter_registers: Option<Register>,
    pub(super) initial_register: InitialRegister,
    pub(super) code: Vec<Instr>,
    pub(super) wide: Vec<WideInstruction>,
    pub(super) handlers: Vec<Handler>,
    pub(super) source_positions: crate::bytecode::SourcePositions,
}

/// The registers, dispatch and register roots of a function, then its code, handlers and source
/// positions. A header supplies the dispatch class of a packed record.
pub(super) fn read_body(
    input: &mut BinaryReader<'_>,
    header: Option<&crate::bytecode::FunctionHeader>,
    locals: u16,
) -> Result<Body, String> {
    let registers = input.u16()?;
    let dispatch = match header {
        Some(header) => header.dispatch,
        None => input.dispatch_class()?,
    };
    let covered = input.flag("register root coverage")?;
    let register_roots = crate::bytecode::RegisterRoots::new(covered);
    let undefined_register = Some(input.u16()?)
        .filter(|register| *register != NO_UNDEFINED_REGISTER)
        .map(Register::from_raw);
    let parameter_registers = Some(input.u16()?)
        .filter(|base| *base != NO_PARAMETER_REGISTERS)
        .map(Register::from_raw);
    let initial_register = read_initial_register(input)?;
    let (code, wide) = read_code(input, locals)?;
    let handlers = input.list(read_handler)?;
    let source_positions = input.source_positions()?;
    Ok(Body {
        registers,
        dispatch,
        register_roots,
        undefined_register,
        parameter_registers,
        initial_register,
        code,
        wide,
        handlers,
        source_positions,
    })
}

/// The register the body's frame starts with, as the encoder wrote it.
fn read_initial_register(input: &mut BinaryReader<'_>) -> Result<InitialRegister, String> {
    match input.u8()? {
        0 => Ok(InitialRegister::Undefined),
        1 => Ok(InitialRegister::I32Zero),
        _ => Err("invalid residual initial register".into()),
    }
}

/// The code and wide code of a record. A narrow instruction naming an atom whose id no longer
/// fits it is widened, as the compiler widens what does not fit (`Compiler::emit`): its wide
/// entry follows the record's own wide code.
fn read_code(
    input: &mut BinaryReader<'_>,
    locals: u16,
) -> Result<(Vec<Instr>, Vec<WideInstruction>), String> {
    let mut widened = Vec::new();
    let mut pc = 0;
    let mut code = input.list(|input| {
        let at = pc;
        pc += 1;
        read_narrow_instruction(input, at, &mut widened)
    })?;
    let mut wide = input.list(read_wide_instruction)?;
    for (at, instruction) in widened {
        code[at] = Instr::wide(wide.len())
            .ok_or_else(|| String::from("residual wide index exceeds domain"))?;
        wide.push(instruction);
    }
    if !crate::bytecode::local_loads_in_bounds(&code, &wide, locals) {
        return Err("invalid residual local load".into());
    }
    Ok((code, wide))
}

/// One narrow instruction at `at`; one that does not fit is pushed to `widened`, and stands in
/// its place until its wide entry is known.
fn read_narrow_instruction(
    input: &mut BinaryReader<'_>,
    at: usize,
    widened: &mut Vec<(usize, WideInstruction)>,
) -> Result<Instr, String> {
    let (op, a, b, c, imm) = input.instruction()?;
    if op.is_wide_marker() {
        return Instr::wide_from_fields(a, b, c, imm)
            .ok_or_else(|| String::from("residual wide index exceeds domain"));
    }
    Ok(Instr::try_new(op, a, b, c, imm).unwrap_or_else(|| {
        widened.push((at, WideInstruction::new(op, a, b, c, imm)));
        // Replaced by the widened entry's marker below.
        Instr::new(Op::Nop, 0, 0, 0, 0)
    }))
}

/// One wide instruction, which may not itself be a wide marker.
fn read_wide_instruction(input: &mut BinaryReader<'_>) -> Result<WideInstruction, String> {
    let (op, a, b, c, imm) = input.instruction()?;
    if op.is_wide_marker() {
        return Err("invalid residual wide opcode".into());
    }
    Ok(WideInstruction::new(op, a, b, c, imm))
}

/// One exception handler: its range, target, thrown-value slot and return target.
fn read_handler(input: &mut BinaryReader<'_>) -> Result<Handler, String> {
    let start = input.u32()?;
    let end = input.u32()?;
    let target = input.u32()?;
    let kind = input.u8()?;
    let slot = input.u16()?;
    let slot = match kind {
        THROWN_VALUE_DISCARDED => None,
        THROWN_VALUE_IN_LOCAL => Some(crate::bytecode::ThrownValueSlot::Local(slot)),
        THROWN_VALUE_IN_REGISTER => Some(crate::bytecode::ThrownValueSlot::Register(
            Register::from_raw(slot),
        )),
        _ => return Err("invalid residual handler slot kind".into()),
    };
    let return_target = input.u32()?;
    let return_slot = input.u16()?;
    let with_depth = input.u16()?;
    Ok(Handler {
        start,
        end,
        target,
        slot,
        return_target: (return_target != u32::MAX).then_some(return_target),
        return_slot: (return_slot != u16::MAX).then_some(return_slot),
        with_depth,
    })
}
