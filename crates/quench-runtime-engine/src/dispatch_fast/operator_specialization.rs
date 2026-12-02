//! dispatch_fast: operator specialization.
#![allow(unused_imports)]
use super::*;

/// Gives each `Binary` record that a `Return` consumes its returning form
/// (`specialize_returning_operator`, the calls thread's). Every other record keeps the handler
/// its generated row or jump row gave it: operand kinds and operators are the rows' own decode
/// (`Binary`, `JumpBinaryFalse`, `Unary`), not handler choices made here.
pub(super) fn specialize_returning_binaries(
    decoded: &[WideInstruction],
    constants: &[Value],
    records: &mut [LaneInstruction],
) {
    let returning_binary = returning_row_of!(
        quench_runtime::bytecode::BINARY_ROW,
        RETURNING_BINARY,
        NOT_LEAF
    ) as *const ();
    for (pc, &instruction) in decoded.iter().enumerate() {
        if records[pc].handler == returning_binary {
            specialize_returning_operator(instruction, constants, &mut records[pc]);
        }
    }
}

/// Whether `instruction` is a plain `Binary` of an arithmetic operator (`arithmetic_operators!`), which
/// `specialize_plain_operators` gives its operator's row.
// HAND-WRITTEN [Meaning Binary]
// Why: checks the Binary meaning and the arithmetic operator to admit a binary row by hand.
// Delete by: a staged row query for arithmetic operators replaces this check; the operator is a parameter of its row.
pub(super) fn arithmetic_binary(instruction: WideInstruction) -> bool {
    macro_rules! pick {
        ($op:expr) => {
            ()
        };
    }
    quench_runtime::staged::meaning::means(
        instruction,
        quench_runtime::staged::meaning::Meaning::Binary,
    ) && instruction.result_flags() == 0
        && arithmetic_operators!(instruction.binary_operator(), pick).is_some()
}

/// Gives each plain `Binary` record of an arithmetic operator that still runs its generated row, at
/// any accumulator field, that operator's `operator_row`: the operator becomes a parameter of the
/// instantiation, so the row neither decodes nor dispatches on it (179 against 64 instructions for an
/// int32 add). Its operand kinds and any int32 constant operand pick the form (`OPERANDS_*`). Its misses go back to the
/// generated row, so every operand pair stays decided by the one staged row.
///
/// Where the registers' int32 kinds (`kinds`) prove every register operand of a record with no
/// accumulator field an int32, it takes the proven form (`OPERANDS_PROVEN`, `OPERANDS_PROVEN_INT32`),
/// which reads them with no tag test; one that reads a speculative register is listed in
/// `speculating` with its checked form (`LaneView::retire_int_speculation`). Where the kinds prove no such
/// operand, a register pair takes the guarded form (`OPERANDS_GUARDED`): it tests the tags and runs the proven one.
pub(super) fn specialize_plain_operators(
    decoded: &[WideInstruction],
    constants: &[Value],
    records: &mut [LaneInstruction],
    accumulator_free: bool,
    kinds: Option<&int_kinds::IntKinds>,
    speculating: &mut Vec<(u32, *const (), *const ())>,
) {
    for (pc, &instruction) in decoded.iter().enumerate() {
        specialize_operator_record(
            pc,
            instruction,
            &mut records[pc],
            constants,
            accumulator_free,
            kinds,
            speculating,
        );
    }
}

/// The generic operator row of record `record`, the record at `pc` running `instruction`, where the
/// record runs a plain form of its operator (`specialize_plain_operators`).
fn specialize_operator_record(
    pc: usize,
    instruction: WideInstruction,
    record: &mut LaneInstruction,
    constants: &[Value],
    accumulator_free: bool,
    kinds: Option<&int_kinds::IntKinds>,
    speculating: &mut Vec<(u32, *const (), *const ())>,
) {
    use lane_frame::OPERANDS_REGISTER_INT32;
    macro_rules! row_at {
        ($acc:expr) => {
            generated_row!(quench_runtime::staged::BINARY_ROW, $acc, FLAG_UNREAD) as Handler
                as *const ()
        };
    }
    let plain = [row_at!(ACC_NONE), row_at!(ACC_B), row_at!(ACC_C)];
    let Some(acc) = plain.iter().position(|row| *row == record.handler) else {
        return;
    };
    if accumulator_free && acc != 0 {
        return;
    }
    if instruction.result_flags() != 0 || instruction.numeric_local_target().is_some() {
        return;
    }
    let (left, right) = (instruction.operand_b(), instruction.operand_c());
    let form = operand_form(constants, left, right);
    // The int32 form's constant, folded into the record (`operator_row` reads it from `mode`, which
    // no fused record has here: fusion runs after this pass and assigns `mode` with its handler).
    if form == OPERANDS_REGISTER_INT32
        && let Some(constant) = constants
            .get(usize::from(right.payload()))
            .and_then(|constant| constant.as_int())
    {
        record.mode = u64::from(constant as u32);
    }
    if let Some(handler) = arithmetic_row(acc, form, instruction.binary_operator()) {
        record.handler = handler as *const ();
        specialize_proven_operator(pc, instruction, record, (form, acc), kinds, speculating);
    } else if instruction.binary_operator() == oxc_ast::ast::BinaryOperator::StrictEquality as u32 {
        record.handler = strict_equality_row::<false> as Handler as *const ();
    } else if instruction.binary_operator() == oxc_ast::ast::BinaryOperator::StrictInequality as u32
    {
        record.handler = strict_equality_row::<true> as Handler as *const ();
    }
}

/// The operand form of a binary operator's `left` and `right` operands: the int32 forms name a
/// constant among the operands (`operand_form`'s register or constant arms).
fn operand_form(
    constants: &[Value],
    left: quench_runtime::bytecode::Operand,
    right: quench_runtime::bytecode::Operand,
) -> u8 {
    use lane_frame::{
        OPERANDS_ANY, OPERANDS_INT32, OPERANDS_REGISTER_CONSTANT, OPERANDS_REGISTER_INT32,
        OPERANDS_REGISTERS,
    };
    use quench_runtime::bytecode::OperandKind::{Constant, Register};
    let int32_constant = |operand: quench_runtime::bytecode::Operand| {
        operand.kind() == Some(Constant)
            && constants
                .get(usize::from(operand.payload()))
                .is_some_and(|constant| constant.as_int().is_some())
    };
    match (left.kind(), right.kind()) {
        (Some(Register), Some(Register)) => OPERANDS_REGISTERS,
        (Some(Register), Some(Constant)) if int32_constant(right) => OPERANDS_REGISTER_INT32,
        (Some(Register), Some(Constant)) => OPERANDS_REGISTER_CONSTANT,
        _ if int32_constant(left) || int32_constant(right) => OPERANDS_INT32,
        _ => OPERANDS_ANY,
    }
}

/// The arithmetic operator row of `operator` for the record's accumulator `acc` and operand `form`
/// (`specialize_operator_record`).
fn arithmetic_row(acc: usize, form: u8, operator: u32) -> Option<Handler> {
    use lane_frame::{
        OPERANDS_ANY, OPERANDS_INT32, OPERANDS_REGISTER_CONSTANT, OPERANDS_REGISTER_INT32,
        OPERANDS_REGISTERS,
    };
    macro_rules! at_form {
        ($acc:expr, $op:expr) => {
            match form {
                OPERANDS_REGISTERS => {
                    operator_row::<
                        { quench_runtime::bytecode::BINARY_ROW as u16 },
                        { $acc },
                        { $op as u8 },
                        OPERANDS_REGISTERS,
                    > as Handler
                }
                OPERANDS_REGISTER_INT32 => {
                    operator_row::<
                        { quench_runtime::bytecode::BINARY_ROW as u16 },
                        { $acc },
                        { $op as u8 },
                        OPERANDS_REGISTER_INT32,
                    > as Handler
                }
                OPERANDS_REGISTER_CONSTANT => {
                    operator_row::<
                        { quench_runtime::bytecode::BINARY_ROW as u16 },
                        { $acc },
                        { $op as u8 },
                        OPERANDS_REGISTER_CONSTANT,
                    > as Handler
                }
                OPERANDS_INT32 => {
                    operator_row::<
                        { quench_runtime::bytecode::BINARY_ROW as u16 },
                        { $acc },
                        { $op as u8 },
                        OPERANDS_INT32,
                    > as Handler
                }
                _ => {
                    operator_row::<
                        { quench_runtime::bytecode::BINARY_ROW as u16 },
                        { $acc },
                        { $op as u8 },
                        OPERANDS_ANY,
                    > as Handler
                }
            }
        };
    }
    macro_rules! pick {
        ($op:expr) => {
            match acc {
                0 => at_form!(ACC_NONE, $op),
                1 => at_form!(ACC_B, $op),
                _ => at_form!(ACC_C, $op),
            }
        };
    }
    arithmetic_operators!(operator, pick)
}

/// The proven form of the generic operator record `record` at `pc` (`specialize_plain_operators`), or
/// its guarded form where the kinds prove neither register of a register pair.
fn specialize_proven_operator(
    pc: usize,
    instruction: WideInstruction,
    record: &mut LaneInstruction,
    (form, acc): (u8, usize),
    kinds: Option<&int_kinds::IntKinds>,
    speculating: &mut Vec<(u32, *const (), *const ())>,
) {
    use lane_frame::{
        OPERANDS_GUARDED, OPERANDS_PROVEN, OPERANDS_PROVEN_INT32, OPERANDS_REGISTER_INT32,
        OPERANDS_REGISTERS,
    };
    let generic = record.handler;
    let (left, right) = (instruction.operand_b(), instruction.operand_c());
    // The proven form, where the kinds prove each register operand an int32.
    let proven = |operand: quench_runtime::bytecode::Operand| {
        operand
            .register_index()
            .is_some_and(|register| kinds.is_some_and(|kinds| kinds.proven(pc, register)))
    };
    let speculative = |operand: quench_runtime::bytecode::Operand| {
        operand.register_index().is_some_and(|register| {
            kinds.is_some_and(|kinds| kinds.of(pc, register) == int_kinds::Kind::Speculative)
        })
    };
    let proven_form = match form {
        OPERANDS_REGISTERS if acc == 0 && proven(left) && proven(right) => Some(OPERANDS_PROVEN),
        OPERANDS_REGISTER_INT32 if acc == 0 && proven(left) => Some(OPERANDS_PROVEN_INT32),
        _ => None,
    };
    macro_rules! proven_at {
        ($op:expr) => {
            if proven_form == Some(OPERANDS_PROVEN) {
                operator_row::<
                    { quench_runtime::bytecode::BINARY_ROW as u16 },
                    ACC_NONE,
                    { $op as u8 },
                    OPERANDS_PROVEN,
                > as Handler
            } else {
                operator_row::<
                    { quench_runtime::bytecode::BINARY_ROW as u16 },
                    ACC_NONE,
                    { $op as u8 },
                    OPERANDS_PROVEN_INT32,
                > as Handler
            }
        };
    }
    if proven_form.is_some()
        && let Some(proven_handler) =
            arithmetic_operators!(instruction.binary_operator(), proven_at)
    {
        if speculative(left) || speculative(right) {
            speculating.push((pc as u32, proven_handler as *const (), generic));
        }
        record.handler = proven_handler as *const ();
    }
    if proven_form.is_none() {
        specialize_guarded_operator(instruction, record, form, acc);
    }
}

/// The guarded form of a register pair's operator record (`OPERANDS_GUARDED`): the same operator's
/// instance that tests the tags once and runs the proven one. Not listed in `speculating`: its guard
/// is the check, and its general form is the record's requicken target. A register and an int32
/// constant keep their int32 form, which tests one tag already.
fn specialize_guarded_operator(
    instruction: WideInstruction,
    record: &mut LaneInstruction,
    form: u8,
    acc: usize,
) {
    use lane_frame::{OPERANDS_GUARDED, OPERANDS_REGISTERS};
    macro_rules! guarded_at {
        ($op:expr) => {
            operator_row::<
                { quench_runtime::bytecode::BINARY_ROW as u16 },
                ACC_NONE,
                { $op as u8 },
                OPERANDS_GUARDED,
            > as Handler
        };
    }
    if form == OPERANDS_REGISTERS
        && acc == 0
        && let Some(guarded_handler) =
            arithmetic_operators!(instruction.binary_operator(), guarded_at)
    {
        record.handler = guarded_handler as *const ();
    }
}

/// Runs each `LoadConst` whose register the next record, a `Return`, returns as one record
/// (`return_constant_miss`). The `Return` record stays for jumps that reach it, and the
/// fused record's general return continues there.
pub(super) fn specialize_constant_returns(records: &mut [LaneInstruction]) {
    let load = generated_row!(
        quench_runtime::staged::LOAD_CONST_ROW,
        ACC_NONE,
        FLAG_UNREAD
    ) as Handler as *const ();
    let ret = return_row!(
        quench_runtime::bytecode::RETURN_ROW,
        returning_code(RETURN_KIND, NOT_LEAF)
    ) as *const ();
    for pc in 0..records.len().saturating_sub(1) {
        if records[pc].handler == load
            && records[pc + 1].handler == ret
            && records[pc + 1].a == records[pc].a
        {
            records[pc].handler = return_row!(
                quench_runtime::bytecode::RETURN_ROW,
                returning_code(CONSTANT_KIND, NOT_LEAF)
            ) as *const ();
        }
    }
}

/// The proved row of the element record running `handler` (`specialize_proved_arrays`): the row of
/// the same opcode with `FLAG_SET`, which reads or replaces its base's element through the proof of
/// the array's storage (`proof_span`) and runs its own full check where that declines.
pub(super) fn proved_row(handler: *const ()) -> Option<Handler> {
    if plain_row::<ELEMENT_READ>(handler) {
        return Some(generated_row!(ELEMENT_READ, ACC_NONE, FLAG_SET));
    }
    // A store keeps its generic record (`set_index_miss`) until a proof names it: the keyed store
    // has no row of its own in the lane, so this is the one place a store's row is installed.
    if handler
        == protocol_row!(ELEMENT_WRITE, ACC_NONE, {
            protocol_family::ELEMENT | protocol_misses::element::SET_INDEX as u16
        }) as Handler as *const ()
    {
        return Some(generated_row!(ELEMENT_WRITE, ACC_NONE, FLAG_SET));
    }
    None
}

/// The proved element read row (`proved_row` of `ELEMENT_READ`), which the primitive bench counts.
#[cfg(test)]
pub(crate) fn proved_element_read_row() -> *const () {
    generated_row!(ELEMENT_READ, ACC_NONE, FLAG_SET) as Handler as *const ()
}

/// The proved element write row (`proved_row` of `ELEMENT_WRITE`), which the primitive bench counts.
#[cfg(test)]
pub(crate) fn proved_element_write_row() -> *const () {
    generated_row!(ELEMENT_WRITE, ACC_NONE, FLAG_SET) as Handler as *const ()
}

/// The span of the array a proved element row (`proved_row`) reads or stores through the proof of its
/// base register's slot (`ArrayStorageProofs::read_span`, `write_span`), proving the array first where
/// the slot holds another. `None` where the array takes the row's own check instead.
///
/// # Safety
/// `context` is the running lane context of `H`, live for the row.
pub(super) unsafe fn proof_span(
    context: *mut u8,
    register: u16,
    base: Value,
    writable: bool,
) -> Option<(std::ptr::NonNull<Value>, usize)> {
    let cx = context.cast::<LaneContext>();
    // SAFETY: the context's proofs and its VM are distinct, both live for the run.
    let (proofs, vm) = unsafe { (&mut (*cx).proofs, vm(cx)) };
    if !proofs.holds(register, base) && !vm.prove_array_storage(proofs, register, base) {
        return None;
    }
    if writable {
        proofs.write_span(register, base)
    } else {
        proofs.read_span(register, base)
    }
}

/// Gives each element read and store whose register base its innermost loop does not
/// redefine the proved row (`proved_row`), which reaches the element through the
/// run's proof of the array's storage (`ArrayStorageProofs`) instead of decoding the array:
/// the loop proves the array once, at its first access, and each access after checks only
/// that its slot still proves the base. A base whose proof slot another such base of the
/// same loop takes keeps its record, as their accesses would evict each other's proofs.
/// V8-v7 NavierStokes, whose `lin_solve` row loop reads four elements and stores one each
/// iteration: 795.3 -> 717.4 instructions per element stored, Callgrind, no-JIT static
/// production build, compile cache and startup snapshot off, x86_64 4 vCPU, 2026-11-01;
/// Crypto -4.7% instructions at fixed iterations, the other six within +0.06%.
///
/// The proofs alone decide soundness, whatever control flow does: a base the loop
/// redefines through a definition `defined_register` does not report only misses its
/// proof, and its record takes the generic one. Aggregate profiles count each generic
/// store, so they keep the generic records.
pub(super) fn specialize_proved_arrays(
    decoded: &[WideInstruction],
    records: &mut [LaneInstruction],
) {
    if cfg!(feature = "profile-aggregate") {
        return;
    }
    let loops = loop_ranges(decoded);
    let candidates = proved_candidates(decoded, records, &loops);
    for &(pc, proved, base, index) in &candidates {
        let slot = quench_runtime::tier_surface::ArrayStorageProofs::slot(base);
        let shared = candidates.iter().any(|&(_, _, other, other_index)| {
            other_index == index
                && other != base
                && quench_runtime::tier_surface::ArrayStorageProofs::slot(other) == slot
        });
        if !shared {
            records[pc].handler = proved as *const ();
        }
    }
}

/// The loop bodies of `decoded`: the ranges from a backward jump's target to the jump.
fn loop_ranges(decoded: &[WideInstruction]) -> Vec<std::ops::RangeInclusive<usize>> {
    decoded
        .iter()
        .enumerate()
        .filter(|(pc, instruction)| {
            instruction.op().immediate_role() == ImmediateRole::JumpTarget
                && instruction.imm() as usize <= *pc
        })
        .map(|(pc, instruction)| instruction.imm() as usize..=pc)
        .collect()
}

/// The candidates of `specialize_proved_arrays`: where no instruction of a record's innermost loop defines its
/// base register.
fn proved_candidates(
    decoded: &[WideInstruction],
    records: &[LaneInstruction],
    loops: &[std::ops::RangeInclusive<usize>],
) -> Vec<(usize, Handler, u16, usize)> {
    // Each candidate: its record, proved row, base register and innermost loop.
    (0..records.len())
        .filter_map(|pc| {
            let proved = proved_row(records[pc].handler)?;
            let base = records[pc].b;
            let (index, _) = loops
                .iter()
                .enumerate()
                .filter(|(_, body)| body.contains(&pc))
                .min_by_key(|(_, body)| body.end() - body.start())?;
            decoded[loops[index].clone()]
                .iter()
                .all(|instruction| instruction.defined_register() != Some(base))
                .then_some((pc, proved, base, index))
        })
        .collect()
}
