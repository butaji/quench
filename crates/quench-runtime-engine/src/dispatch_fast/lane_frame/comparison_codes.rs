use super::*;

/// The fixed comparison code of the `JumpBinaryFalse` record `test` (`target_run`'s `$cmp`): its
/// operator among `TARGET_COMPARISONS` and its operands a register and a register or a constant.
/// `0` (the record's own comparison, switched on at run time) for any other.
pub(crate) fn target_comparison(test: &crate::dispatch_fast::LaneInstruction) -> u8 {
    use quench_runtime::bytecode::OperandKind::{Constant, Register};
    let Some(index) = TARGET_COMPARISONS.iter().position(|operator| *operator == u32::from(test.a)) else { return 0 };
    let constant = match (Operand(test.b).kind(), Operand(test.c).kind()) {
        (Some(Register), Some(Register)) => false,
        (Some(Register), Some(Constant)) => true,
        _ => return 0,
    };
    1 + (index * OPERAND_FORMS_INDEX) as u8 + u8::from(constant)
}

/// The operators a `Binary` fused with a truth jump fixes at install (`fused::equality_fusion`), by index: `==`, `!=`, `===`, `!==`.
pub(super) const EQUALITY_OPERATORS: [u32; 4] = {
    use oxc_ast::ast::BinaryOperator as B;
    [B::Equality as u32, B::Inequality as u32, B::StrictEquality as u32, B::StrictInequality as u32]
};

/// The right operand forms of a fixed equality: two registers (0); a register and an int32 constant (1), which
/// the record's `mode` holds from `EQUALITY_IMMEDIATE_SHIFT`; a register and any other constant (2), read from the context.
pub(crate) const EQUALITY_FORMS: u8 = 3;

/// Where a fixed equality's int32 constant sits in its record's `mode`, above every settings bit (`MODE_RAW_OUT` is the highest).
pub(crate) const EQUALITY_IMMEDIATE_SHIFT: u32 = 32;
const _: () = assert!(quench_runtime::staged::MODE_RAW_OUT < 1 << EQUALITY_IMMEDIATE_SHIFT);

/// The `CMP` code of a fixed equality: operator index `index` in `EQUALITY_OPERATORS`, operand form `form`. 1 to 12; 0 is none.
pub(crate) const fn equality_code(index: u8, form: u8) -> u8 { 1 + EQUALITY_FORMS * index + form }

/// The operator (a `BinaryOperator`'s value) and operand form a fixed-equality `CMP` code names (`equality_code`); `None` for 0.
pub(crate) const fn equality_fixed(code: u8) -> Option<(u32, u8)> {
    if code == 0 { return None; }
    let index = (code - 1) / EQUALITY_FORMS;
    Some((EQUALITY_OPERATORS[index as usize], (code - 1) % EQUALITY_FORMS))
}

/// The `FUSED_TARGET` copy slot of no row: `target_run`'s `$copy` for a target run with no copy.
pub(super) const NO_COPY: u16 = quench_runtime::staged::NO_LINK;


/// The first `FLAG` of a comparison jump whose operator its instance fixes (`compare_jump_row`):
/// `FLAG_COMPARE + compare_slot(operator)`, past every other flag.
pub(super) const FLAG_COMPARE: u8 = 200;
/// The operators a comparison jump's instance fixes: the comparison operator codes (`binary_operator`):
/// the equalities and relations (0 to 7), then `in` and `instanceof`.
pub(super) const COMPARE_OPERATORS: u8 = 10;

/// The slots of `in` and `instanceof` among `COMPARE_OPERATORS`, after the equalities and relations' slots.
pub(super) const IN_SLOT: u8 = 8;
pub(super) const INSTANCEOF_SLOT: u8 = 9;

/// The slot of comparison `operator` among `COMPARE_OPERATORS`; `None` for an arithmetic operator,
/// which no comparison jump tests.
pub(super) const fn compare_slot(operator: u32) -> Option<u8> {
    use oxc_ast::ast::BinaryOperator as B;
    if operator <= B::GreaterEqualThan as u32 { Some(operator as u8) }
    else if operator == B::In as u32 { Some(IN_SLOT) }
    else if operator == B::Instanceof as u32 { Some(INSTANCEOF_SLOT) }
    else { None }
}

/// `compare_slot`'s inverse.
pub(super) const fn slot_operator(slot: u8) -> u32 {
    use oxc_ast::ast::BinaryOperator as B;
    match slot { IN_SLOT => B::In as u32, INSTANCEOF_SLOT => B::Instanceof as u32, slot => slot as u32 }
}

/// The comparisons whose jumps also have instances that fix their operand kinds (`FLAG_COMPARE_FORMED`):
/// the relations and the equalities a loop, a recursion or a state test (`this.state == STATE_X`) makes.
pub(super) const FORMED_COMPARISONS: [u32; 8] = {
    use oxc_ast::ast::BinaryOperator as B;
    [B::LessThan as u32, B::LessEqualThan as u32, B::GreaterThan as u32, B::GreaterEqualThan as u32,
        B::StrictEquality as u32, B::StrictInequality as u32, B::Equality as u32, B::Inequality as u32]
};
/// The first `FLAG` of a comparison jump that fixes its operator, a `FORMED_COMPARISONS` entry, and its
/// operand kinds: `FLAG_COMPARE_FORMED + 2 * entry + form`, where form 0 is two registers and 1 a register
/// and a constant (`compare_operands`).
pub(super) const FLAG_COMPARE_FORMED: u8 = FLAG_COMPARE + COMPARE_OPERATORS;
const _: () = assert!(FLAG_COMPARE_FORMED as usize + 2 * FORMED_COMPARISONS.len() <= 256);

/// The nullish tests a comparison jump's instance fixes (`FLAG_COMPARE_NULLISH + entry`): an equality of a
/// register and a constant `null` or `undefined` (`x == null`, `v === undefined`, `??`'s two tests), as
/// `(strict, negated, null)`. Loose equality holds for either constant alike, so its entries name `null`.
pub(super) const NULLISH_TESTS: [(bool, bool, bool); 6] =
    [(false, false, true), (false, true, true), (true, false, false), (true, true, false), (true, false, true), (true, true, true)];
/// The first `FLAG` of a nullish test's instance: past the formed instances.
pub(super) const FLAG_COMPARE_NULLISH: u8 = FLAG_COMPARE_FORMED + 2 * FORMED_COMPARISONS.len() as u8;
const _: () = assert!(FLAG_COMPARE_NULLISH as usize + NULLISH_TESTS.len() <= 256);

/// The nullish test `(strict, negated, null)` a comparison jump's `flag` fixes, `None` for any other flag.
pub(super) const fn nullish_flag(flag: u8) -> Option<(bool, bool, bool)> {
    if flag >= FLAG_COMPARE_NULLISH && ((flag - FLAG_COMPARE_NULLISH) as usize) < NULLISH_TESTS.len() {
        Some(NULLISH_TESTS[(flag - FLAG_COMPARE_NULLISH) as usize])
    } else {
        None
    }
}

/// The nullish test instance of a comparison jump of `operator` whose right operand is the constant
/// `constant`, its left a register: `None` for any other operator or constant.
pub(super) fn nullish_jump_row<const BACKWARD: bool>(operator: u32, constant: Value) -> Option<Handler> {
    macro_rules! row { ($flag:expr) => { row_jump!({ quench_runtime::staged::COMPARE_JUMP_ROW }, BACKWARD, { $flag }, { quench_runtime::staged::NO_LINK }, { quench_runtime::staged::NO_LINK }, { quench_runtime::staged::NO_LINK }) as Handler } }
    macro_rules! tests { ($($n:literal)+) => { [$(row!(FLAG_COMPARE_NULLISH + $n)),+] } }
    let (strict, negated) = quench_runtime::vm::operations::equality_operator(operator)?;
    let null = if constant.is_null() { true } else if constant.is_undefined() { false } else { return None };
    let entry = NULLISH_TESTS.iter().position(|&test| test == (strict, negated, null || !strict))?;
    let table: [Handler; NULLISH_TESTS.len()] = tests!(0 1 2 3 4 5);
    Some(table[entry])
}

/// The Boolean tests a comparison jump's instance fixes (`FLAG_COMPARE_BOOLEAN + entry`): an identity test of a
/// register and a constant `true` or `false` (`x === true`, `x !== false`), as `(expected, negated)`.
pub(super) const BOOLEAN_TESTS: [(bool, bool); 4] = [(true, false), (true, true), (false, false), (false, true)];
/// The first `FLAG` of a Boolean test's instance: past the nullish instances.
pub(super) const FLAG_COMPARE_BOOLEAN: u8 = FLAG_COMPARE_NULLISH + NULLISH_TESTS.len() as u8;
const _: () = assert!(FLAG_COMPARE_BOOLEAN as usize + BOOLEAN_TESTS.len() <= 256);

/// The Boolean test `(expected, negated)` a comparison jump's `flag` fixes, `None` for any other flag.
pub(super) const fn boolean_flag(flag: u8) -> Option<(bool, bool)> {
    if flag >= FLAG_COMPARE_BOOLEAN && ((flag - FLAG_COMPARE_BOOLEAN) as usize) < BOOLEAN_TESTS.len() {
        Some(BOOLEAN_TESTS[(flag - FLAG_COMPARE_BOOLEAN) as usize])
    } else {
        None
    }
}

/// The Boolean test instance of a comparison jump of `operator` whose right operand is the constant `constant`,
/// its left a register: `None` for any other operator (only strict equality) or constant (only a Boolean).
pub(super) fn boolean_jump_row<const BACKWARD: bool>(operator: u32, constant: Value) -> Option<Handler> {
    macro_rules! row { ($flag:expr) => { row_jump!({ quench_runtime::staged::COMPARE_JUMP_ROW }, BACKWARD, { $flag }, { quench_runtime::staged::NO_LINK }, { quench_runtime::staged::NO_LINK }, { quench_runtime::staged::NO_LINK }) as Handler } }
    macro_rules! tests { ($($n:literal)+) => { [$(row!(FLAG_COMPARE_BOOLEAN + $n)),+] } }
    let (strict, negated) = quench_runtime::vm::operations::equality_operator(operator)?;
    if !strict { return None }
    let expected = constant.as_bool()?;
    let entry = BOOLEAN_TESTS.iter().position(|&test| test == (expected, negated))?;
    let table: [Handler; BOOLEAN_TESTS.len()] = tests!(0 1 2 3);
    Some(table[entry])
}

/// The first `FLAG` of a comparison jump whose operands the view's int32 kinds prove int32s (`proven_compare_jump`):
/// `FLAG_COMPARE_PROVEN + 2 * entry + form`, the operator and operand form of `FLAG_COMPARE_FORMED`. It ends the
/// flag space: the last instance is 251.
pub(super) const FLAG_COMPARE_PROVEN: u8 = FLAG_COMPARE_BOOLEAN + BOOLEAN_TESTS.len() as u8;
const _: () = assert!(FLAG_COMPARE_PROVEN as usize + 2 * FORMED_COMPARISONS.len() <= 256);

/// The operand forms of a comparison jump's operator instance: two registers, then a register and a constant
/// (`compare_operands`); `OPERAND_FORMS_INDEX` is the same count as a `usize`.
pub(super) const OPERAND_FORMS: u8 = 2;
pub(super) const OPERAND_FORMS_INDEX: usize = 2;

/// The `2 * entry + form` offset of a comparison jump's operator-and-operands instance, formed or proven
/// (`FLAG_COMPARE_FORMED`, `FLAG_COMPARE_PROVEN`); `None` for any other flag.
pub(super) const fn operand_fixed_offset(flag: u8) -> Option<u8> {
    let len = OPERAND_FORMS_INDEX * FORMED_COMPARISONS.len();
    if flag >= FLAG_COMPARE_FORMED && ((flag - FLAG_COMPARE_FORMED) as usize) < len {
        Some(flag - FLAG_COMPARE_FORMED)
    } else if flag >= FLAG_COMPARE_PROVEN && ((flag - FLAG_COMPARE_PROVEN) as usize) < len {
        Some(flag - FLAG_COMPARE_PROVEN)
    } else {
        None
    }
}

/// The operator a comparison jump's `flag` fixes, `None` for any other flag.
pub(super) const fn compare_flag(flag: u8) -> Option<u32> {
    if flag >= FLAG_COMPARE && flag < FLAG_COMPARE + COMPARE_OPERATORS { return Some(slot_operator(flag - FLAG_COMPARE)) }
    if let Some(offset) = operand_fixed_offset(flag) {
        return Some(FORMED_COMPARISONS[(offset / OPERAND_FORMS) as usize]);
    }
    None
}

/// Whether a comparison jump's `flag` fixes its right operand as a register (`Some(false)`) or a constant
/// (`Some(true)`), its left one being a register; `None` where it fixes no operand kinds.
pub(super) const fn compare_operands(flag: u8) -> Option<bool> {
    match operand_fixed_offset(flag) {
        Some(offset) => Some(offset % OPERAND_FORMS == 1),
        None => None,
    }
}

/// Whether a comparison jump's `flag` is a proven instance (`FLAG_COMPARE_PROVEN`), whose operands are int32s.
pub(super) const fn proven_compare_flag(flag: u8) -> bool {
    flag >= FLAG_COMPARE_PROVEN && ((flag - FLAG_COMPARE_PROVEN) as usize) < OPERAND_FORMS_INDEX * FORMED_COMPARISONS.len()
}

/// The proven instance of a comparison jump at `2 * entry + form` (`proven_compare_flag`), for the record's direction.
pub(super) fn proven_compare_row<const BACKWARD: bool>(offset: usize) -> Option<Handler> {
    macro_rules! row { ($flag:expr) => { row_jump!({ quench_runtime::staged::COMPARE_JUMP_ROW }, BACKWARD, { $flag }, { quench_runtime::staged::NO_LINK }, { quench_runtime::staged::NO_LINK }, { quench_runtime::staged::NO_LINK }) as Handler } }
    macro_rules! proven { ($($n:literal)+) => { [$(row!(FLAG_COMPARE_PROVEN + $n)),+] } }
    let table: [Handler; 2 * FORMED_COMPARISONS.len()] = proven!(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15);
    table.get(offset).copied()
}

/// The proven instance of the plain comparison jump `record` (`jump_row` of `COMPARE_JUMP_ROW`, not yet run), where
/// `proven` says the view's int32 kinds prove a register operand an int32: its left operand is such a register, its
/// right one such a register or an int32 constant (`mode` takes the constant), and its operator a `FORMED_COMPARISONS`
/// one that `record` decodes to. Returns the proven instance and the formed instance `compare_jump_row` chooses for
/// the same operands, the handler the record takes back where the proof retires. `None` otherwise, the record unchanged.
pub(crate) fn proven_compare_jump(record: &mut LaneInstruction, constants: &[Value], proven: impl Fn(Operand) -> bool + Copy) -> Option<(Handler, Handler)> {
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
pub(super) fn formed_compare_of(record: &LaneInstruction) -> Option<(usize, Operand, Operand)> {
    let operator = u32::from(record.a);
    let entry = FORMED_COMPARISONS.iter().position(|&formed| formed == operator)?;
    let decodes_so = matches!(Operation::<u64, ()>::decode_generic(quench_runtime::staged::Fields::wide(LaneFields::<{ quench_runtime::staged::COMPARE_JUMP_ROW }>(record))),
        Some(Operation::CompareJump { comparison, .. }) if comparison == quench_runtime::staged::Comparison::of_operator(operator));
    decodes_so.then_some((entry, Operand(record.b), Operand(record.c)))
}

pub(super) fn proven_compare_of<const BACKWARD: bool>(record: &mut LaneInstruction, constants: &[Value], proven: impl Fn(Operand) -> bool) -> Option<(Handler, Handler)> {
    use quench_runtime::bytecode::OperandKind::{Constant, Register};
    let (entry, left, right) = formed_compare_of(record)?;
    if left.kind() != Some(Register) || !proven(left) { return None }
    let operator = FORMED_COMPARISONS[entry];
    let (form, mode) = match right.kind() {
        Some(Register) if proven(right) => (0, 0),
        Some(Constant) => {
            let constant = constants.get(usize::from(right.payload()))?;
            if constant.as_int().is_none() { return None }
            (1, constant.to_bits())
        }
        _ => return None,
    };
    let formed = compare_jump_row::<BACKWARD>(operator, left, right)?;
    let proven_handler = proven_compare_row::<BACKWARD>(2 * entry + form)?;
    if form == 1 { record.mode = mode; }
    Some((proven_handler, formed))
}

/// The guarded instances of a register-register comparison jump, by `FORMED_COMPARISONS` entry (`compare_guarded_row`).
pub(super) fn compare_guarded_instances<const BACKWARD: bool>() -> [Handler; FORMED_COMPARISONS.len()] {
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
        return None
    };
    let (entry, left, right) = formed_compare_of(record)?;
    if left.kind() != Some(quench_runtime::bytecode::OperandKind::Register) || right.kind() != Some(quench_runtime::bytecode::OperandKind::Register) { return None }
    if backward { compare_guarded_instances::<true>().get(entry).copied() } else { compare_guarded_instances::<false>().get(entry).copied() }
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

/// Whether `handler`, a `compare_jump_row` instance, fixes its right operand as a constant: one of the
/// formed register-constant instances (`compare_operands`).
pub(super) fn compare_operands_of<const BACKWARD: bool>(handler: Handler) -> Option<bool> {
    macro_rules! row { ($flag:expr) => { row_jump!({ quench_runtime::staged::COMPARE_JUMP_ROW }, BACKWARD, { $flag }, { quench_runtime::staged::NO_LINK }, { quench_runtime::staged::NO_LINK }, { quench_runtime::staged::NO_LINK }) as Handler } }
    macro_rules! constant_formed { ($($n:literal)+) => { [$(row!(FLAG_COMPARE_FORMED + $n)),+] } }
    let constant: [Handler; FORMED_COMPARISONS.len()] = constant_formed!(1 3 5 7 9 11 13 15);
    Some(constant.iter().any(|row| *row as *const () == handler as *const ()))
}

/// The instance of the comparison jump row whose comparison is `operator`'s, and whose operand kinds are
/// `left` and `right`'s where the operator is a `FORMED_COMPARISONS` one and those are a register and a
/// register or a constant; `None` past the codes.
pub(super) fn compare_jump_row<const BACKWARD: bool>(operator: u32, left: Operand, right: Operand) -> Option<Handler> {
    use quench_runtime::bytecode::OperandKind::{Constant, Register};
    macro_rules! row { ($flag:expr) => { row_jump!({ quench_runtime::staged::COMPARE_JUMP_ROW }, BACKWARD, { $flag }, { quench_runtime::staged::NO_LINK }, { quench_runtime::staged::NO_LINK }, { quench_runtime::staged::NO_LINK }) as Handler } }
    macro_rules! formed { ($($n:literal)+) => { [$(row!(FLAG_COMPARE_FORMED + $n)),+] } }
    let form = match (left.kind(), right.kind()) {
        (Some(Register), Some(Register)) => Some(0),
        (Some(Register), Some(Constant)) => Some(1),
        _ => None,
    };
    if let (Some(entry), Some(form)) = (FORMED_COMPARISONS.iter().position(|&formed| formed == operator), form) {
        let table: [Handler; 2 * FORMED_COMPARISONS.len()] = formed!(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15);
        return Some(table[2 * entry + form]);
    }
    macro_rules! rows { ($($n:literal)+) => { [$(row!(FLAG_COMPARE + $n)),+] } }
    let table: [Handler; COMPARE_OPERATORS as usize] = rows!(0 1 2 3 4 5 6 7 8 9);
    table.get(usize::from(compare_slot(operator)?)).copied()
}

/// The plain comparison jump row (`jump_row`) of `handler` where it is an instance its first run moved to
/// (`compare_jump_row`, or a `compare_guarded_row` either direction); `None` for any other handler. A record moved back to its plain row
/// takes its instance again at its next run, so the move undoes only what the run learned.
pub(crate) fn unformed_compare_jump(handler: *const ()) -> Option<Handler> {
    fn instances<const BACKWARD: bool>() -> [Handler; COMPARE_OPERATORS as usize + 4 * FORMED_COMPARISONS.len() + NULLISH_TESTS.len() + BOOLEAN_TESTS.len()] {
        macro_rules! row { ($flag:expr) => { row_jump!({ quench_runtime::staged::COMPARE_JUMP_ROW }, BACKWARD, { $flag }, { quench_runtime::staged::NO_LINK }, { quench_runtime::staged::NO_LINK }, { quench_runtime::staged::NO_LINK }) as Handler } }
        macro_rules! rows { ($($n:literal)+) => { [$(row!(FLAG_COMPARE + $n)),+] } }
        rows!(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31 32 33 34 35 36 37 38 39 40 41 42 43 44 45 46 47 48 49 50 51)
    }
    const _: () = assert!(COMPARE_OPERATORS as usize + 4 * FORMED_COMPARISONS.len() + NULLISH_TESTS.len() + BOOLEAN_TESTS.len() == 52);
    if instances::<false>().iter().any(|row| *row as *const () == handler) { return Some(jump_row::<{ quench_runtime::staged::COMPARE_JUMP_ROW }>(false)) }
    if instances::<true>().iter().any(|row| *row as *const () == handler) { return Some(jump_row::<{ quench_runtime::staged::COMPARE_JUMP_ROW }>(true)) }
    if compare_guarded_instances::<false>().iter().any(|row| *row as *const () == handler) { return Some(jump_row::<{ quench_runtime::staged::COMPARE_JUMP_ROW }>(false)) }
    if compare_guarded_instances::<true>().iter().any(|row| *row as *const () == handler) { return Some(jump_row::<{ quench_runtime::staged::COMPARE_JUMP_ROW }>(true)) }
    None
}
