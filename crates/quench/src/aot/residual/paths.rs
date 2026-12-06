//! Access-path identity of field reads (`ops::holder`): two reads of one path (`this.v.elms`) in one straight run of
//! code, with nothing between that may write a field or call, read one value, so a bound proved of the first holds of
//! the second. The path is the fact; the holder of every read of it is the register of its first read in the run.
use super::kinds::Context;
use quench_runtime::bytecode::{ControlFlowLayout, FieldBase, FieldLookup, WideInstruction};
use quench_runtime::staged::meaning_residual::{
    is_binary_opcode, is_get_field_opcode, is_get_index_opcode, is_inc_dec_opcode,
    is_load_const_opcode, is_load_this_opcode, is_move_opcode, is_unary_opcode,
};

/// What a register holds as a path from a root: `this`, the value one instruction of the run defined, or the value
/// a register held where the run begins; a field read extends its base's path by its atom.
#[derive(Clone, Debug, PartialEq)]
enum Path {
    This,
    Defined(usize),
    Entry(u16),
    Field(Box<Path>, u32),
}

/// The pc of the instruction that last wrote `register` before `pc` in its run: the code since the last instruction
/// a jump lands on, which only falls through or branches forward out of the run. `None` where the run defines none.
fn definition(cx: &Context<'_>, pc: usize, register: u16) -> Option<usize> {
    let code = cx.bodies.code(cx.function);
    let mut at = pc;
    while at > 0 && !cx.bodies.lands(cx.function, at) {
        at -= 1;
        if code[at]
            .written_registers()
            .any(|written| written == register)
        {
            return Some(at);
        }
        if !continues(code[at]) {
            return None;
        }
    }
    None
}

/// Whether the code after `instruction` runs only after it: it falls through, or branches out and falls through.
fn continues(instruction: WideInstruction) -> bool {
    matches!(
        instruction.op().control_flow_layout(),
        ControlFlowLayout::Fallthrough | ControlFlowLayout::ConditionalJump
    )
}

/// The field a read takes by name from a base register (`None` for `this`): its atom and base. A read through
/// any other base (a frame local, a nested lookup) names no path.
fn field_read(instruction: WideInstruction) -> Option<(u32, Option<u16>)> {
    if !is_get_field_opcode(instruction) {
        return None;
    }
    match instruction.field_lookup()? {
        FieldLookup::Atom { atom, base, .. } if base == FieldBase::THIS => Some((atom, None)),
        FieldLookup::Atom { atom, base, .. } => Some((atom, Some(base.register_index()?))),
        FieldLookup::Site(_) => None,
    }
}

/// The path of the value `register` holds at `pc`.
fn path(cx: &Context<'_>, pc: usize, register: u16) -> Path {
    let Some(at) = definition(cx, pc, register) else {
        return Path::Entry(register);
    };
    let instruction = cx.bodies.code(cx.function)[at];
    if is_load_this_opcode(instruction) {
        return Path::This;
    }
    if is_move_opcode(instruction) {
        if let Some(source) = instruction.operand_b().register_index() {
            return path(cx, at, source);
        }
    }
    match field_read(instruction) {
        Some((atom, Some(base))) => Path::Field(Box::new(path(cx, at, base)), atom),
        Some((atom, None)) => Path::Field(Box::new(Path::This), atom),
        None => Path::Defined(at),
    }
}

/// Whether `instruction` writes no field and calls nothing: a read, a copy, a number's operation or a branch.
fn writes_nothing(instruction: WideInstruction) -> bool {
    is_load_const_opcode(instruction)
        || is_move_opcode(instruction)
        || is_unary_opcode(instruction)
        || is_inc_dec_opcode(instruction)
        || is_binary_opcode(instruction)
        || is_load_this_opcode(instruction)
        || is_get_field_opcode(instruction)
        || is_get_index_opcode(instruction)
        || instruction.op().control_flow_layout() == ControlFlowLayout::ConditionalJump
}

/// The register of the first read in its run of the path a field read at `pc` defines `register` by, where nothing
/// between writes a field or calls: every read of the path holds to it. `None` for a register no field read defines.
pub(super) fn first_read(cx: &Context<'_>, pc: usize, register: u16) -> Option<u16> {
    let defined = definition(cx, pc, register)?;
    let (atom, _) = field_read(cx.bodies.code(cx.function)[defined])?;
    let wanted = path(cx, pc, register);
    let code = cx.bodies.code(cx.function);
    let (mut at, mut first) = (defined, register);
    while at > 0 && !cx.bodies.lands(cx.function, at) {
        at -= 1;
        let instruction = code[at];
        if !writes_nothing(instruction) {
            break;
        }
        let read = instruction.defined_register();
        if let (Some((read_atom, _)), Some(read)) = (field_read(instruction), read) {
            if read_atom == atom && path(cx, at + 1, read) == wanted {
                first = read;
            }
        }
    }
    Some(first)
}
