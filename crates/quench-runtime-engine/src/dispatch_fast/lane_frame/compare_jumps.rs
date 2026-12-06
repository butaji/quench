//! The comparison jump's instances: the formed, proven and guarded rows, and the instance lookup.

use super::*;

/// The operand pair of comparison jump instance `FLAG`'s record (`row_operands`), its constant from
/// the record's `mode` where the instance fixes a register and a constant (`compare_operands`).
#[inline(always)]
pub(super) fn compare_jump_operands<const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    i: &LaneInstruction,
) -> (Value, Value) {
    let unread = Value::integer(0);
    let payload = quench_runtime::bytecode::Operand::PAYLOAD_MASK;
    // A formed instance's left operand is a register (`compare_jump_row`), read without the kind decode.
    match const { compare_operands(FLAG) } {
        Some(true) => (r.get(i.b & payload), Value::from_bits(i.mode)),
        Some(false) => (r.get(i.b & payload), r.get(i.c & payload)),
        None => (
            crate::dispatch_fast::operand_value_in_lane(cx, r, i.b).unwrap_or(unread),
            crate::dispatch_fast::operand_value_in_lane(cx, r, i.c).unwrap_or(unread),
        ),
    }
}

/// The proven instance of a comparison jump at `2 * entry + form` (`proven_compare_flag`), for the record's direction.
pub(super) fn proven_compare_row<const BACKWARD: bool>(offset: usize) -> Option<Handler> {
    macro_rules! row {
        ($flag:expr) => {
            row_jump!(
                { quench_runtime::staged::COMPARE_JUMP_ROW },
                BACKWARD,
                { $flag },
                { quench_runtime::staged::NO_LINK },
                { quench_runtime::staged::NO_LINK },
                { quench_runtime::staged::NO_LINK }
            ) as Handler
        };
    }
    macro_rules! proven { ($($n:literal)+) => { [$(row!(FLAG_COMPARE_PROVEN + $n)),+] } }
    let table: [Handler; 2 * FORMED_COMPARISONS.len()] =
        proven!(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15);
    table.get(offset).copied()
}

/// The proven instance of the plain comparison jump `record` (`jump_row` of `COMPARE_JUMP_ROW`, not yet run), where
/// `proven` says the view's int32 kinds prove a register operand an int32: its left operand is such a register, its
/// right one such a register or an int32 constant (`mode` takes the constant), and its operator a `FORMED_COMPARISONS`
/// one that `record` decodes to. Returns the proven instance and the formed instance `compare_jump_row` chooses for
/// the same operands, the handler the record takes back where the proof retires. `None` otherwise, the record unchanged.
pub(crate) fn proven_compare_jump(
    record: &mut LaneInstruction,
    constants: &[Value],
    proven: impl Fn(Operand) -> bool + Copy,
) -> Option<(Handler, Handler)> {
    const OP: u16 = quench_runtime::staged::COMPARE_JUMP_ROW;
    if record.handler == jump_row::<OP>(true) as *const () {
        proven_compare_of::<true>(record, constants, proven)
    } else if record.handler == jump_row::<OP>(false) as *const () {
        proven_compare_of::<false>(record, constants, proven)
    } else {
        None
    }
}

/// The `FORMED_COMPARISONS` entry and the operands of the plain comparison jump `record` (`COMPARE_JUMP_ROW`, its
/// handler checked by the caller), where its operator is one of those and its record decodes to that comparison.
// HAND-WRITTEN [Operation CompareJump]
// Why: decodes a plain comparison-jump record and checks its comparison against the operator field by hand
// Delete by: a decode or reads query on the staged compare row (staged/effects.rs) should answer whether the record matches
pub(super) fn formed_compare_of(record: &LaneInstruction) -> Option<(usize, Operand, Operand)> {
    let operator = u32::from(record.a);
    let entry = FORMED_COMPARISONS
        .iter()
        .position(|&formed| formed == operator)?;
    let decodes_so = matches!(Operation::<u64, ()>::decode_generic(quench_runtime::staged::Fields::wide(LaneFields::<{ quench_runtime::staged::COMPARE_JUMP_ROW }>(record))),
        Some(Operation::CompareJump { comparison, .. }) if comparison == quench_runtime::staged::Comparison::of_operator(operator));
    decodes_so.then_some((entry, Operand(record.b), Operand(record.c)))
}

pub(super) fn proven_compare_of<const BACKWARD: bool>(
    record: &mut LaneInstruction,
    constants: &[Value],
    proven: impl Fn(Operand) -> bool,
) -> Option<(Handler, Handler)> {
    use quench_runtime::bytecode::OperandKind::{Constant, Register};
    let (entry, left, right) = formed_compare_of(record)?;
    if left.kind() != Some(Register) || !proven(left) {
        return None;
    }
    let operator = FORMED_COMPARISONS[entry];
    let (form, mode) = match right.kind() {
        Some(Register) if proven(right) => (0, 0),
        Some(Constant) => {
            let constant = constants.get(usize::from(right.payload()))?;
            if constant.as_int().is_none() {
                return None;
            }
            (1, constant.to_bits())
        }
        _ => return None,
    };
    let formed = compare_jump_row::<BACKWARD>(operator, left, right)?;
    let proven_handler = proven_compare_row::<BACKWARD>(OPERAND_FORMS_INDEX * entry + form)?;
    if form == 1 {
        record.mode = mode;
    }
    Some((proven_handler, formed))
}

/// The guarded instances of a register-register comparison jump, by `FORMED_COMPARISONS` entry (`compare_guarded_row`).
pub(super) fn compare_guarded_instances<const BACKWARD: bool>()
-> [Handler; FORMED_COMPARISONS.len()] {
    macro_rules! guarded { ($($n:literal)+) => { [$(compare_guarded_row::<BACKWARD, $n> as Handler),+] } }
    guarded!(0 1 2 3 4 5 6 7)
}

/// The guarded instance of the plain comparison jump `record` (`COMPARE_JUMP_ROW`, not yet run) whose two operands are
/// registers and whose operator is a `FORMED_COMPARISONS` one it decodes to (`formed_compare_of`). `None` otherwise.
pub(crate) fn guarded_compare_jump(record: &LaneInstruction) -> Option<Handler> {
    const OP: u16 = quench_runtime::staged::COMPARE_JUMP_ROW;
    let backward = if record.handler == jump_row::<OP>(true) as *const () {
        true
    } else if record.handler == jump_row::<OP>(false) as *const () {
        false
    } else {
        return None;
    };
    let (entry, left, right) = formed_compare_of(record)?;
    if left.kind() != Some(quench_runtime::bytecode::OperandKind::Register)
        || right.kind() != Some(quench_runtime::bytecode::OperandKind::Register)
    {
        return None;
    }
    if backward {
        compare_guarded_instances::<true>().get(entry).copied()
    } else {
        compare_guarded_instances::<false>().get(entry).copied()
    }
}

script_handler! {
    /// The comparison jump over two registers, its operator `FORMED_COMPARISONS[ENTRY]`, that the view's int32 kinds do not
    /// prove (`guarded_compare_jump`). It tests both registers' int32 tags, once per execution: an int32 pair runs the proven
    /// instance (`proven_compare_row`) over the same record. Any other pair requickens the record to its formed register and
    /// register instance (`compare_jump_row`) for good.
    pub(crate) fn compare_guarded_row<BACKWARD: bool, ENTRY: u8>(cx, r, ip, i, view) {
        // SAFETY: `guarded_compare_jump` installed this form on a record whose two operands are registers, which it keeps.
        let (left, right) = unsafe { (Operand(i.b).register_index().unwrap_unchecked(), Operand(i.c).register_index().unwrap_unchecked()) };
        if r.int(left).is_some() && r.int(right).is_some() {
            if let Some(proven) = proven_compare_row::<BACKWARD>(2 * usize::from(ENTRY)) {
                sibling!(proven, r, ip, view)
            }
        }
        let general = compare_jump_row::<BACKWARD>(FORMED_COMPARISONS[usize::from(ENTRY)], Operand(i.b), Operand(i.c))
            .unwrap_or(jump_row::<{ quench_runtime::staged::COMPARE_JUMP_ROW }>(BACKWARD));
        requicken(ip, general);
        sibling!(general, r, ip, view)
    }
}

/// Whether `compare_jump_row` forms the comparison `operator` over `left` and `right` as one of its
/// register-constant instances (`compare_operands`), which read the constant from the record's `mode`.
pub(super) fn formed_with_constant(operator: u32, left: Operand, right: Operand) -> bool {
    FORMED_COMPARISONS.contains(&operator) && comparison_form(left, right) == Some(1)
}

/// The operand form of a comparison jump over `left` and `right`: register and register (`0`), or register and
/// constant (`1`); `None` for any other operand kinds.
fn comparison_form(left: Operand, right: Operand) -> Option<usize> {
    use quench_runtime::bytecode::OperandKind::{Constant, Register};
    match (left.kind(), right.kind()) {
        (Some(Register), Some(Register)) => Some(0),
        (Some(Register), Some(Constant)) => Some(1),
        _ => None,
    }
}

/// The instance of the comparison jump row `FLAG` of one direction.
fn compare_instance<const BACKWARD: bool, const FLAG: u8>() -> Handler {
    row_jump!(
        { quench_runtime::staged::COMPARE_JUMP_ROW },
        BACKWARD,
        { FLAG },
        { quench_runtime::staged::NO_LINK },
        { quench_runtime::staged::NO_LINK },
        { quench_runtime::staged::NO_LINK }
    ) as Handler
}

/// The steady instances of the formed comparison jumps, at `2 * entry + form` (`compare_steady_row`).
fn compare_steady_instances<const BACKWARD: bool>() -> [Handler; 2 * FORMED_COMPARISONS.len()] {
    macro_rules! steady { ($($n:literal)+) => { [$(compare_steady_row::<BACKWARD, { FLAG_COMPARE_FORMED + $n }> as Handler),+] } }
    steady!(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15)
}

script_handler! {
    /// The formed comparison jump `FLAG` (`compare_jump_row`) in its steady case, decided before anything spills: two
    /// int32s, two Numbers whose kinds the record's byte already holds (`noted_by_words`), or two records' identity once
    /// the byte holds `OTHER`, so there is nothing to note. Any other pair runs the formed instance's step, which notes it.
    pub(crate) fn compare_steady_row<BACKWARD: bool, FLAG: u8>(cx, r, ip, i, view) {
        const OP: u16 = quench_runtime::staged::COMPARE_JUMP_ROW;
        let operator = const { match compare_flag(FLAG) { Some(operator) => operator, None => 0 } };
        let (left, right) = compare_jump_operands::<FLAG>(cx, r, i);
        // SAFETY: the record is this comparison record of the running view.
        let noted = |left, right| unsafe { crate::dispatch_fast::operand_feedback::noted_by_words(cx, ip, left, right) };
        let steady = if left.is_record() && right.is_record() {
            Vm::word_identity_equality(operator, left, right).filter(|_| noted(left, left))
        } else if Value::int_pair(left, right).is_some() || noted(left, right) {
            quench_runtime::vm::operations::number_relation(operator, left, right).map(|(holds, _)| holds)
        } else {
            None
        };
        let Some(holds) = steady else {
            sibling!(compare_instance::<BACKWARD, FLAG>(), r, ip, view)
        };
        let negate = Operation::<u64, ()>::decode_generic(quench_runtime::staged::Fields::wide(LaneFields::<OP>(i))).is_some_and(|row| row.jumps_when_false());
        if holds != negate {
            resume!(cx, crate::dispatch_fast::take_jump(cx, r, ip, BACKWARD, view, None))
        }
        next!(cx, r, following(ip), view)
    }
}

/// The instance of the comparison jump row whose comparison is `operator`'s, and whose operand kinds are
/// `left` and `right`'s where the operator is a `FORMED_COMPARISONS` one and those are a register and a
/// register or a constant; `None` past the codes.
pub(super) fn compare_jump_row<const BACKWARD: bool>(
    operator: u32,
    left: Operand,
    right: Operand,
) -> Option<Handler> {
    let form = comparison_form(left, right);
    if let (Some(entry), Some(form)) = (
        FORMED_COMPARISONS
            .iter()
            .position(|&formed| formed == operator),
        form,
    ) {
        return Some(compare_steady_instances::<BACKWARD>()[OPERAND_FORMS_INDEX * entry + form]);
    }
    if form == Some(0) && compare_slot(operator) == Some(INSTANCEOF_SLOT) {
        return Some(compare_instance::<BACKWARD, FLAG_COMPARE_INSTANCEOF>());
    }
    compare_slot(operator).map(|_| plain_compare_jump::<BACKWARD>(operator))
}

/// The instance of the comparison jump row that fixes comparison `operator` alone (`FLAG_COMPARE`), which
/// decides any operands: what a formed instance leaves past its steady case.
pub(super) fn plain_compare_jump<const BACKWARD: bool>(operator: u32) -> Handler {
    macro_rules! rows { ($($n:literal)+) => { [$(compare_instance::<BACKWARD, { FLAG_COMPARE + $n }>()),+] } }
    let table: [Handler; COMPARE_OPERATORS as usize] = rows!(0 1 2 3 4 5 6 7 8 9);
    table[usize::from(compare_slot(operator).unwrap_or(INSTANCEOF_SLOT))]
}

/// The plain comparison jump row (`jump_row`) of `handler` where it is an instance its first run moved to
/// (`compare_jump_row`, or a `compare_guarded_row` either direction); `None` for any other handler. A record moved back to its plain row
/// takes its instance again at its next run, so the move undoes only what the run learned.
pub(crate) fn unformed_compare_jump(handler: *const ()) -> Option<Handler> {
    let backward = if moved_compare_jump::<false>(handler) {
        false
    } else if moved_compare_jump::<true>(handler) {
        true
    } else {
        return None;
    };
    Some(jump_row::<{ quench_runtime::staged::COMPARE_JUMP_ROW }>(
        backward,
    ))
}

/// Whether `handler` is an instance a record of one direction takes from its plain row: its operator's, its
/// steady or its guarded one.
fn moved_compare_jump<const BACKWARD: bool>(handler: *const ()) -> bool {
    compare_jump_instances::<BACKWARD>()
        .into_iter()
        .chain(compare_steady_instances::<BACKWARD>())
        .chain(compare_guarded_instances::<BACKWARD>())
        .any(|row| row as *const () == handler)
}

/// Every plain comparison jump instance of one direction: the operator rows, the formed rows, the nullish
/// and the boolean tests, and `instanceof` over two registers.
fn compare_jump_instances<const BACKWARD: bool>() -> [Handler;
    COMPARE_OPERATORS as usize
        + 4 * FORMED_COMPARISONS.len()
        + NULLISH_TESTS.len()
        + BOOLEAN_TESTS.len()
        + 1] {
    macro_rules! row {
        ($flag:expr) => {
            row_jump!(
                { quench_runtime::staged::COMPARE_JUMP_ROW },
                BACKWARD,
                { $flag },
                { quench_runtime::staged::NO_LINK },
                { quench_runtime::staged::NO_LINK },
                { quench_runtime::staged::NO_LINK }
            ) as Handler
        };
    }
    macro_rules! rows { ($($n:literal)+) => { [$(row!(FLAG_COMPARE + $n)),+] } }
    rows!(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31 32 33 34 35 36 37 38 39 40 41 42 43 44 45 46 47 48 49 50 51 52)
}
const _: () = assert!(
    COMPARE_OPERATORS as usize
        + 4 * FORMED_COMPARISONS.len()
        + NULLISH_TESTS.len()
        + BOOLEAN_TESTS.len()
        + 1
        == 53
        && FLAG_COMPARE as usize + 53 == FLAG_COMPARE_INSTANCEOF as usize + 1
);
