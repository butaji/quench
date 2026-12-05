//! Narrowing of the operands of a comparison jump on each of its branches.
use super::homes::{loaded_local, register_copies};
use super::*;

/// `state` on the branch of a comparison jump `taken` (the jump is taken where its comparison fails): each Number
/// operand narrowed by the interval the relation leaves it (`reals::narrow`), and each int32 operand narrowed by the
/// relation that holds on that branch (`narrow_int32`). `None` where that relation holds for no value of an int32
/// side: the branch is never taken, so the state does not reach its successor.
// HAND-WRITTEN [op JumpBinaryFalse]
// Why: matches the JumpBinaryFalse comparison operator by hand to bound the int32 ranges on each branch.
// Delete by: an edge fact minted at publish for the compare bounds, or a staged compare row query, replaces this operator match.
pub(crate) fn bounded<'s>(
    cx: &Context<'_>,
    state: &'s [Val],
    (pc, instruction): (usize, WideInstruction),
    taken: bool,
) -> Option<Cow<'s, [Val]>> {
    if !quench_runtime::staged::meaning::is_jump_binary_false(instruction) {
        return Some(Cow::Borrowed(state));
    }
    let state = reals::narrow(cx, state, (pc, instruction), taken);
    Some(Cow::Owned(match relation(instruction, taken) {
        Some(relation) => narrow_int32(cx, state, pc, relation, taken)?,
        None => state,
    }))
}

/// The relation a comparison jump's branch holds, `low < high` (or `<=` where not `strict`) between its two operands:
/// the comparison's own where the branch is not `taken`, else its complement (`high <= low`, or `<`), where the
/// comparison fails. `None` for an operator that is no relation.
pub(crate) fn relation(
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
    let low_range =
        IntRange::bounds(i64::MIN, above.max - gap).and_then(|bound| below.intersect(bound))?;
    let high_range =
        IntRange::bounds(below.min + gap, i64::MAX).and_then(|bound| above.intersect(bound))?;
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

/// The integers an operand of a comparison may be on a branch, when the operand is an int32 side: an `undefined` the
/// branch's failure makes an int32, an int32's own range, or an integer past int32 (which compares exactly too).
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
pub(crate) fn set_narrowed(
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
