//! The kinds a branch's edge narrows: a truthiness test, a comparison's operands against `null`, and the pointer
//! comparisons that keep their identity.
use super::super::kinds::{Context, Val, branch_truth, operand, register};
use oxc_ast::ast::BinaryOperator as B;
use quench_runtime::bytecode::{Operand, Traits, WideInstruction};
use std::borrow::Cow;

/// The rank of the equalities a comparison of pointers keeps (an object's identity, or null); `None` for another.
pub(in crate::aot::residual) fn pointer_rank(operator: u32, left: &Val, right: &Val) -> Option<u8> {
    let equality = [
        B::StrictEquality,
        B::StrictInequality,
        B::Equality,
        B::Inequality,
    ]
    .iter()
    .any(|op| *op as u32 == operator);
    // `undefined` and `null` are words apart, which a loose equality reads as one (`register_emit::UNDEFINED_WORD`).
    let word = |kind: &Val| kind.is_pointer() || *kind == Val::Undefined;
    (equality && word(left) && word(right) && !blurred(operator, left, right))
        .then_some(super::super::kinds::RANK_POINTER)
}

/// Whether a strict equality of `left` and `right` cannot tell `null` from `undefined`. A closure set that may be absent
/// holds both as 0, so a strict equality of it with a value that may be absent too declines.
fn blurred(operator: u32, left: &Val, right: &Val) -> bool {
    let strict = operator == B::StrictEquality as u32 || operator == B::StrictInequality as u32;
    strict && (absent_set(left) || absent_set(right)) && may_be_absent(left) && may_be_absent(right)
}

/// Whether `kind` is a closure set that may be absent.
fn absent_set(kind: &Val) -> bool {
    matches!(kind, Val::Closures(_, true))
}

/// Whether `kind` may hold `null` or `undefined`.
fn may_be_absent(kind: &Val) -> bool {
    matches!(
        kind,
        Val::Null | Val::Undefined | Val::Nullish(_) | Val::Ref(_) | Val::Union(_, true)
    ) || absent_set(kind)
}

/// `state` as the successor of `instruction` sees it, `taken` the branch where a comparison
/// jump's comparison fails: a test of a maybe-null object against null narrows it to the
/// object on the branch where it is not null, and to null on the other; `None` where the test
/// already decides that the branch is never taken (a null on its not-null branch, an object on
/// its null branch).
// Why: matches the JumpBinaryFalse opcode and reads its operator to narrow the state on a comparison.
// Delete by: a compare-jump narrowing on the staged row (staged/compare.rs) should supply the operator facts, with no opcode test here.
pub(in crate::aot::residual) fn narrowed<'s>(
    cx: &Context<'_>,
    state: &'s [Val],
    (pc, instruction): (usize, WideInstruction),
    taken: bool,
) -> Option<Cow<'s, [Val]>> {
    if instruction.op().traits().has(Traits::TRUTHINESS_JUMP) {
        return truthiness_narrowed(cx, state, (pc, instruction), taken);
    }
    if !quench_runtime::staged::meaning_residual::is_jump_binary_false_opcode(instruction) {
        return Some(Cow::Borrowed(state));
    }
    comparison_narrowed(cx, state, (pc, instruction), taken)
}

/// `state` on the edge `taken` of a truthiness branch the register's kind does not decide: a maybe-null word is an
/// address where it is truthy and `null` where not, so each edge narrows it (`Val::truth`).
fn truthiness_narrowed<'s>(
    cx: &Context<'_>,
    state: &'s [Val],
    (pc, instruction): (usize, WideInstruction),
    taken: bool,
) -> Option<Cow<'s, [Val]>> {
    // A truthiness branch the register's kind decides follows its one edge (`kinds::branch_truth`).
    let traits = instruction.op().traits();
    let kind = register(state, instruction.register_a()).ok();
    let Some(truth) = branch_truth(state, instruction).ok().flatten() else {
        return Some(maybe_null_narrowed(
            cx,
            state,
            (pc, instruction),
            taken,
            kind,
        ));
    };
    if (truth == traits.has(Traits::JUMPS_ON_TRUE)) != taken {
        return None;
    }
    Some(Cow::Borrowed(state))
}

/// `state` on an edge `taken` where the truthiness of a maybe-null register (`kind`) is unknown: the register, and the
/// local it was loaded from (`ops::loaded_local`), take the kind of their truthy or `null` edge.
fn maybe_null_narrowed<'s>(
    cx: &Context<'_>,
    state: &'s [Val],
    (pc, instruction): (usize, WideInstruction),
    taken: bool,
    kind: Option<Val>,
) -> Cow<'s, [Val]> {
    let truthy = instruction.op().traits().has(Traits::JUMPS_ON_TRUE) == taken;
    let narrow = match (kind, truthy) {
        (Some(Val::Ref(_)), false) => Val::Null,
        (Some(Val::Ref(class) | Val::Nullish(Some(class))), true) => Val::Object(class),
        // A closure set that may be absent is not a closure on its falsy edge, where `undefined` may still be it.
        (Some(Val::Closures(functions, true)), true) => Val::Closures(functions, false),
        // A probe that holds: the method, read from the string the word holds.
        (Some(Val::StringProbe(method)), true) => {
            let state = match super::super::ops::probed_word(cx, pc, instruction.register_a()) {
                Some(word) => with_kind(Cow::Borrowed(state), word, Val::Str),
                None => Cow::Borrowed(state),
            };
            return with_kind(
                state,
                usize::from(instruction.register_a()),
                Val::Closure(method),
            );
        }
        (Some(kind), _) => kind,
        (None, _) => return Cow::Borrowed(state),
    };
    let state = match super::super::ops::loaded_local(cx, pc, instruction.register_a()) {
        Some(home) => with_kind(Cow::Borrowed(state), home, narrow),
        None => Cow::Borrowed(state),
    };
    with_kind(state, usize::from(instruction.register_a()), narrow)
}

/// `state` on the edge `taken` of a comparison jump: `None` where the test decides that edge is never taken, else the
/// operands narrowed to the kinds that edge leaves them (a maybe-null object against null).
fn comparison_narrowed<'s>(
    cx: &Context<'_>,
    state: &'s [Val],
    (pc, instruction): (usize, WideInstruction),
    taken: bool,
) -> Option<Cow<'s, [Val]>> {
    let operator = instruction.binary_operator_field();
    let kind_of = |side| operand(cx, state, side).unwrap_or(Val::Top);
    let (left, right) = (
        kind_of(instruction.operand_b()),
        kind_of(instruction.operand_c()),
    );
    // A comparison the kinds decide takes its one edge: the jump is taken where the comparison is false.
    if let Some(holds) = super::super::ops::decided(cx.facts, operator, &left, &right) {
        return (holds != taken).then_some(Cow::Borrowed(state));
    }
    // The edge where an object test holds keeps the classes it holds for (`instance::held`).
    if let Some(held) = super::super::instance::held(cx.facts, operator, &left, &right) {
        return held_edge(cx, state, (pc, instruction), taken, held);
    }
    let Some((not_null, loose)) = null_test(operator, taken) else {
        return Some(Cow::Borrowed(state));
    };
    let sides = [instruction.operand_b(), instruction.operand_c()];
    null_narrowed(
        cx,
        pc,
        Cow::Borrowed(state),
        (&sides, &[left, right]),
        (not_null, loose),
    )
}

/// `state` on the edge `taken` of a comparison that an object test (`held`) holds: where the test is false, the operand
/// it narrows (`operand_b`) takes the kind `held` keeps.
fn held_edge<'s>(
    cx: &Context<'_>,
    state: &'s [Val],
    (pc, instruction): (usize, WideInstruction),
    taken: bool,
    held: Val,
) -> Option<Cow<'s, [Val]>> {
    let mut state = Cow::Borrowed(state);
    if !taken {
        let register = instruction.operand_b().register_index()?;
        super::super::ops::set_narrowed(cx, pc, state.to_mut(), register, held);
    }
    Some(state)
}

/// Whether a comparison `operator` is a null test on the edge `taken`, as `(not_null, loose)`: whether that edge is the
/// not-null one, and whether the test is loose (`==`, `!=`). `None` where the operator is no equality.
fn null_test(operator: u32, taken: bool) -> Option<(bool, bool)> {
    let unequal = operator == B::Inequality as u32 || operator == B::StrictInequality as u32;
    let equal = operator == B::Equality as u32 || operator == B::StrictEquality as u32;
    if !unequal && !equal {
        return None;
    }
    let not_null = (unequal && !taken) || (equal && taken);
    // A strict test against `null` leaves `undefined` on its not-null edge (`register_emit::UNDEFINED_WORD`).
    let loose = operator == B::Equality as u32 || operator == B::Inequality as u32;
    Some((not_null, loose))
}

/// `state` with each operand a `null` is compared with narrowed on the edge where it is `null` or not (`not_null`),
/// `None` where the test decides that the edge is never taken.
fn null_narrowed<'s>(
    cx: &Context<'_>,
    pc: usize,
    mut state: Cow<'s, [Val]>,
    (sides, kinds): (&[Operand; 2], &[Val; 2]),
    (not_null, loose): (bool, bool),
) -> Option<Cow<'s, [Val]>> {
    for (at, side) in sides.iter().enumerate() {
        if kinds[1 - at] != Val::Null {
            continue;
        }
        state = narrow_against_null(cx, pc, state, side, &kinds[at], (not_null, loose))?;
    }
    Some(state)
}

/// The kind a loose test against `null` leaves an operand of kind `kind` on its not-null edge, where that narrows it to a
/// kind of its own: a closure set's present closures, a string, an int32. `None` otherwise.
fn loose_narrowing(kind: &Val, (not_null, loose): (bool, bool)) -> Option<Val> {
    if !(loose && not_null) {
        return None;
    }
    match kind {
        // A loose test against `null` leaves a closure set's absent word only where it holds a closure.
        Val::Closures(functions, true) => Some(Val::Closures(*functions, false)),
        // A loose test against `null` leaves a string that may be absent only where it is a string.
        Val::NullishStr => Some(Val::Str),
        // A loose test against `null` leaves an int32-or-absent value only where it holds its int32.
        Val::Optional(range, _) => Some(Val::Int(*range)),
        _ => None,
    }
}

/// `state` with operand `side`, of kind `kind`, narrowed against the `null` it is compared with, on the edge where it is
/// `null` or not (`not_null`). `None` where the test decides that the edge is never taken.
fn narrow_against_null<'s>(
    cx: &Context<'_>,
    pc: usize,
    mut state: Cow<'s, [Val]>,
    side: &Operand,
    kind: &Val,
    (not_null, loose): (bool, bool),
) -> Option<Cow<'s, [Val]>> {
    if let Some(narrowed) = loose_narrowing(kind, (not_null, loose)) {
        let register = side.register_index()?;
        super::super::ops::set_narrowed(cx, pc, state.to_mut(), register, narrowed);
        return Some(state);
    }
    match (kind, not_null) {
        (Val::Null, true) | (Val::Object(_), false) => None,
        (Val::Undefined, not_null) if not_null == loose => None,
        (Val::Nullish(Some(class)), true) if loose => Some(with_kind(
            state,
            usize::from(side.register_index()?),
            Val::Object(*class),
        )),
        (Val::Ref(class), _) => {
            let kind = if not_null {
                Val::Object(*class)
            } else {
                Val::Null
            };
            Some(with_kind(state, usize::from(side.register_index()?), kind))
        }
        _ => Some(state),
    }
}

/// `state` with `slot` holding `kind`: borrowed where it already does, else an owned copy that holds it.
fn with_kind<'s>(state: Cow<'s, [Val]>, slot: usize, kind: Val) -> Cow<'s, [Val]> {
    if state[slot] == kind {
        return state;
    }
    let mut owned = state.into_owned();
    owned[slot] = kind;
    Cow::Owned(owned)
}
