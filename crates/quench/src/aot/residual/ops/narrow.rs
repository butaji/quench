//! Narrowing on a comparison jump: the kinds each side holds on the branch, the registers and the local that hold the
//! same value, and the home a loaded value was read from (`loaded_local`).
use super::*;

/// `state` on the branch of a comparison jump `taken` (the jump is taken where its comparison fails): each Number
/// operand narrowed by the interval the relation leaves it (`reals::narrow`), and each int32 operand narrowed by the
/// relation that holds on that branch (`narrow_int32`). `None` where that relation holds for no value of an int32
/// side: the branch is never taken, so the state does not reach its successor.
pub(in crate::aot::residual) fn bounded<'s>(
    cx: &Context<'_>,
    state: &'s [Val],
    (pc, instruction): (usize, WideInstruction),
    taken: bool,
) -> Option<Cow<'s, [Val]>> {
    if !quench_runtime::staged::meaning::is_jump_binary_false(instruction) {
        return Some(Cow::Borrowed(state));
    }
    let state = super::reals::narrow(cx, state, (pc, instruction), taken);
    Some(Cow::Owned(match relation(instruction, taken) {
        Some(relation) => narrow_int32(cx, state, pc, relation, taken)?,
        None => state,
    }))
}

/// The relation a comparison jump's branch holds, `low < high` (or `<=` where not `strict`) between its two operands:
/// the comparison's own where the branch is not `taken`, else its complement (`high <= low`, or `<`), where the
/// comparison fails. `None` for an operator that is no relation.
pub(in crate::aot::residual) fn relation(
    instruction: WideInstruction,
    taken: bool,
) -> Option<(Operand, Operand, bool)> {
    let operator = instruction.binary_operator_field();
    let (b, c) = (instruction.operand_b(), instruction.operand_c());
    let (low, high, strict) = match operator {
        op if op == B::LessThan as u32 => (b, c, true),
        op if op == B::GreaterThan as u32 => (c, b, true),
        op if op == B::LessEqualThan as u32 => (b, c, false),
        op if op == B::GreaterEqualThan as u32 => (c, b, false),
        _ => return None,
    };
    // Where the comparison fails, its complement holds: `!(low < high)` is `high <= low`.
    Some(if taken {
        (high, low, !strict)
    } else {
        (low, high, strict)
    })
}

/// `state` with each int32 side of the relation `(low, high, strict)` narrowed to the range it leaves on the branch
/// (`bounded`). An int32 or `undefined` where the relation holds: `undefined` (NaN) fails every relation, so it is the
/// int32. A low side at least 0 and below an array's length is an index in its bounds (`Val::Below`). Int32 operands
/// only, so no NaN makes both branches fail. `None` where a side's range is empty on the branch: no value of the side
/// holds the relation there, so the branch is never taken (an empty narrowing is not an unnarrowed side).
fn narrow_int32(
    cx: &Context<'_>,
    mut state: Vec<Val>,
    pc: usize,
    (low, high, strict): (Operand, Operand, bool),
    taken: bool,
) -> Option<Vec<Val>> {
    let (Some(below), Some(above)) = (
        int32_side(cx, &state, low, taken),
        int32_side(cx, &state, high, taken),
    ) else {
        return Some(state);
    };
    let gap = i64::from(strict);
    let low_range = IntRange::bounds(i64::MIN, integral::below(above.max, gap))
        .and_then(|bound| below.intersect(bound))?;
    let high_range = IntRange::bounds(integral::above(below.min, gap), i64::MAX)
        .and_then(|bound| above.intersect(bound))?;
    let length = match operand(cx, &state, high) {
        Ok(Val::Length(bound)) if strict => Some(bound),
        _ => None,
    };
    for (side, range, length) in [(low, low_range, length), (high, high_range, None)] {
        let Some(register) = side.register_index() else {
            continue;
        };
        if let Some(kind) = narrowed_int32(operand(cx, &state, side).ok(), range, length) {
            set_narrowed(cx, pc, &mut state, register, kind);
        }
    }
    Some(state)
}

/// The integers an int32 side of a comparison holds on the branch: an `undefined`-or-int32 where the branch is not taken
/// holds its range, an int32 its own, an integer past int32 its binary64 range; `None` where the side is no int32.
fn int32_side(cx: &Context<'_>, state: &[Val], side: Operand, taken: bool) -> Option<IntRange> {
    match operand(cx, state, side).ok()? {
        Val::Optional(range, false) if !taken => Some(range),
        kind if kind.rank() == Some(RANK_INT32) => kind
            .range()
            .and_then(|range| range.intersect(IntRange::FULL)),
        // An integer past int32 compares exactly too (no NaN): its range narrows as an int32's does.
        Val::Integer(range) => Some(range),
        _ => None,
    }
}

/// The kind an int32 side of kind `kind` takes narrowed to `range`: an index below the array length `length` it is
/// compared with, where it is at least 0, else an int32 (or an index of its own array) in the range.
fn narrowed_int32(kind: Option<Val>, range: IntRange, length: Option<Bound>) -> Option<Val> {
    Some(match (kind, length) {
        // An integer past int32 keeps its binary64 word: it narrows to an `Integer`, never to an int32 index.
        (Some(Val::Integer(_)), _) => Val::Integer(range),
        (_, Some(bound)) if range.min >= 0 => Val::Below(bound, range),
        (Some(Val::Int(_) | Val::Optional(..)), _) => Val::Int(range),
        (Some(Val::Below(bound, _)), _) => Val::Below(bound, range),
        _ => return None,
    })
}

/// Narrows `register` to `kind` on a branch, and the local it was loaded from and each register copied from it or to
/// it: they hold the same value until the comparison (`loaded_local`, `register_copies`).
pub(in crate::aot::residual) fn set_narrowed(
    cx: &Context<'_>,
    pc: usize,
    state: &mut [Val],
    register: u16,
    kind: Val,
) {
    // The local the register was loaded from holds the same value until the comparison.
    if let Some(local) = loaded_local(cx, pc, register) {
        state[local] = kind.clone();
    }
    // So does each register copied from it, or that it was copied from, with neither rewritten since.
    for copy in register_copies(cx, pc, register) {
        if let Some(slot) = state.get_mut(usize::from(copy)) {
            *slot = kind.clone();
        }
    }
    state[usize::from(register)] = kind;
}

fn unchanged_between(range: &[WideInstruction], a: u16, b: u16) -> bool {
    !range
        .iter()
        .any(|i| i.written_registers().any(|w| w == a || w == b))
}

/// The registers that hold `register`'s value at the comparison at `pc`: each a register copy (the catalog's
/// register-copy column) of it, or that it copies, in the block before `pc` (no jump lands between), with
/// neither register written again before the comparison.
pub(in crate::aot::residual) fn register_copies(cx: &Context<'_>, pc: usize, register: u16) -> Vec<u16> {
    let code = cx.bodies.code(cx.function);
    let lands = |at: usize| cx.bodies.lands(cx.function, at);
    let mut copies = Vec::new();
    let mut at = pc;
    while at > 0 && !lands(at) {
        at -= 1;
        let instruction = code[at];
        let copy = instruction.op().copies_register();
        let later = &code[at + 1..pc];
        if instruction.written_registers().any(|w| w == register) {
            // A copy into the register: its source holds the value too, where neither is written since.
            if let Some(from) = copy
                .then(|| instruction.register_b())
                .filter(|&from| from != register && unchanged_between(later, from, register))
            {
                copies.push(from);
            }
            break;
        }
        // A copy of the register into another: that one holds the value, where it is not written since.
        if copy
            && instruction.register_b() == register
            && unchanged_between(later, instruction.result_register(), register)
        {
            copies.push(instruction.result_register());
        }
    }
    copies
}
/// The home past the registers of the local that the instruction before `pc` in its block loaded into `register`,
/// where nothing between rewrote the register or the local and no jump lands between: the comparison at `pc` reads
/// the local's value, so what it proves of the register it proves of the local.
pub(in crate::aot::residual) fn loaded_local(
    cx: &Context<'_>,
    pc: usize,
    register: u16,
) -> Option<usize> {
    let lands = |at: usize| cx.bodies.lands(cx.function, at);
    let mut at = pc;
    while at > 0 {
        if lands(at) {
            return None;
        }
        at -= 1;
        if let Trace::Home(home) = trace_home(cx, pc, at, register) {
            return home;
        }
    }
    None
}

/// What the instruction at `at`, before the comparison at `pc`, says of the home of `register`: a home it keeps
/// (`Home`, `None` where it keeps none), or nothing, and the walk goes on (`Next`).
enum Trace {
    Home(Option<usize>),
    Next,
}

/// The trace of the instruction at `at` for `register` (`loaded_local`).
fn trace_home(cx: &Context<'_>, pc: usize, at: usize, register: u16) -> Trace {
    let instruction = cx.bodies.code(cx.function)[at];
    let traits = instruction.op().traits();
    // A capture read is forwarded to its next read (`heap::capture_home`), so the bound holds there too.
    if traits.has(Traits::CAPTURE_LOAD) && instruction.result_register() == register {
        return Trace::Home(capture_read_home(cx, pc, at, instruction));
    }
    // A read of `this`'s field is kept in its home (`heap::this_home`) until a store of the field or a call.
    if let Some(atom) = this_read_atom(instruction, register) {
        return Trace::Home(this_read_home(cx, pc, at, atom));
    }
    if traits.has(Traits::FRAME_LOCAL_LOAD) && instruction.result_register() == register {
        return Trace::Home(local_read_home(cx, pc, at, instruction));
    }
    if instruction.written_registers().any(|written| written == register)
        || instruction.op().control_flow_layout()
            != quench_runtime::bytecode::ControlFlowLayout::Fallthrough
    {
        return Trace::Home(None);
    }
    Trace::Next
}

/// The atom of a read of `this`'s field that defines `register`, where the instruction is no store of its own field.
fn this_read_atom(instruction: WideInstruction, register: u16) -> Option<u32> {
    if instruction.defined_register() == Some(register)
        && !instruction.op().traits().has(Traits::OWN_FIELD_WRITE)
    {
        super::heap::this_atom(instruction)
    } else {
        None
    }
}

/// The home of a read of `this`'s field `atom` at `at`, kept until a store of the field or a call before `pc`.
fn this_read_home(cx: &Context<'_>, pc: usize, at: usize, atom: u32) -> Option<usize> {
    let home = super::heap::this_home(cx, atom)?;
    let rewritten = cx.bodies.code(cx.function)[at + 1..pc]
        .iter()
        .any(|later| super::heap::this_atom(*later) == Some(atom) || later.op().makes_script_call());
    (!rewritten).then_some(home)
}

/// The home of a capture read at `at` (`heap::capture_home`), kept until a store to the same capture before `pc`.
fn capture_read_home(
    cx: &Context<'_>,
    pc: usize,
    at: usize,
    instruction: WideInstruction,
) -> Option<usize> {
    let home = super::heap::capture_home(cx, instruction)?;
    let rewritten = cx.bodies.code(cx.function)[at + 1..pc]
        .iter()
        .any(|later| {
            later.op().traits().has(Traits::CAPTURE_STORE)
                && (later.capture_depth(), later.capture_slot())
                    == (instruction.capture_depth(), instruction.capture_slot())
        });
    (!rewritten).then_some(home)
}

/// The home of a frame local's read at `at`: the local's slot past the registers, kept until a store to the slot
/// before `pc`.
fn local_read_home(
    cx: &Context<'_>,
    pc: usize,
    at: usize,
    instruction: WideInstruction,
) -> Option<usize> {
    let slot = usize::from(quench_runtime::staged::window_slot(instruction.imm()));
    let rewritten = cx.bodies.code(cx.function)[at + 1..pc]
        .iter()
        .any(|later| {
            later.op().traits().has(Traits::STORES_LOCAL_SLOT)
                && usize::from(quench_runtime::staged::window_slot(later.imm())) == slot
        });
    (!rewritten).then_some(cx.registers + slot)
}
