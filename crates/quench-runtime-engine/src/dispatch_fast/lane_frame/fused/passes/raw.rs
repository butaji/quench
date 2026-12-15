//! The raw-result proofs of the install passes: which producer's double result may stay raw (a chain's raw
//! links, a pair's raw-out), as the liveness of its register and the jump targets of the function allow.

use super::*;

/// Whether the double result of the producer at `producer` keeps its raw bits (a chain's raw link):
/// the next record reads that register as an operand, and the register is dead after the next record
/// or the next record writes it. A keyed element access (`keyed`) reads it as its key alone, so its
/// base and a store's value must not name the register. Liveness is asked only where the link shape holds.
pub(super) fn chain_link_raw(
    records: &[RecordDraft],
    live: Option<&quench_runtime::compile::liveness::RegisterMasks>,
    producer: usize,
    keyed: bool,
) -> bool {
    let (first, second) = (&records[producer], &records[producer + 1]);
    let names = |field: u16| Operand(field).register_index() == Some(Register::from_raw(first.a));
    let dead_after = || {
        live.and_then(|masks| masks.get(producer + AFTER_PAIR))
            .is_some_and(|after| {
                quench_runtime::compile::liveness::register_dead(after, usize::from(first.a))
            })
    };
    if keyed {
        names(second.c) && !names(second.b) && second.a != first.a && dead_after()
    } else {
        (names(second.b) || names(second.c)) && (second.a == first.a || dead_after())
    }
}

/// Records a raw result may pass over between its producer and its consumer (`raw_out_link`): the
/// plain increment and element read rows (`plain_row`), at any flag. Neither jumps nor calls, and a
/// jump row or a call row never matches these two opcodes' plain rows.
fn passed_row(kind: RowKind) -> bool {
    plain_row(kind, quench_runtime::bytecode::index::INC_DEC)
        || plain_row(kind, quench_runtime::bytecode::index::GET_INDEX)
}

/// The jump targets of a function's decoded instructions, where it has raw results (`raw_results`: no handler in the
/// function, which a catch could read any register of), or `None` where none are taken or one cannot be named: a Wasm
/// branch table's entries are not its immediate, so no record between two others is then known to be unentered. A
/// `JumpTarget` immediate names its target.
pub(super) fn jump_targets(
    decoded: &[quench_runtime::bytecode::WideInstruction],
    raw_results: bool,
) -> Option<quench_runtime::bitset::BitSet> {
    if !raw_results {
        return None;
    }
    let mut targets = quench_runtime::bitset::BitSet::new(decoded.len());
    for instruction in decoded {
        let op = instruction.op();
        if quench_runtime::staged::wasm_branch_table(op) {
            return None;
        }
        if !op.control_flow_layout().jumps() {
            continue;
        }
        if op.immediate_role() != quench_runtime::bytecode::ImmediateRole::JumpTarget {
            return None;
        }
        let target = usize::try_from(instruction.jump_target()).ok()?;
        if target >= decoded.len() {
            return None;
        }
        targets.insert(target);
    }
    Some(targets)
}

/// How many records `raw_out_link` passes over at most, past the producer's next record.
const RAW_PASS: usize = 6;

/// Whether a fused record's last link `producer` keeps its double result raw (`MODE_RAW_OUT`):
/// the first record after it that names the producer's register is a Number binary row (`number_binary_row`)
/// that reads the register as an operand, and the register is dead after that record or that record writes it.
/// The records between them name neither the register nor anything else that could read it: each is a
/// `passed_row`, not a jump target (`targets`, from `jump_targets`), and none is a jump or a call. Its raw
/// bits are then only ever read as the Number operand of that row, which reads a raw double as a Number
/// (`number_operand`). `targets` is `None` where the function's jump targets are unknown: no record passes.
pub(super) fn raw_out_link(
    records: &[RecordDraft],
    decoded: &[quench_runtime::bytecode::WideInstruction],
    live: Option<&quench_runtime::compile::liveness::RegisterMasks>,
    targets: Option<&quench_runtime::bitset::BitSet>,
    producer: usize,
) -> bool {
    let Some(targets) = targets else { return false };
    let register = records[producer].a;
    let Some(consumer) = raw_pass_consumer(records, targets, register, producer) else {
        return false;
    };
    let next = &records[consumer];
    let reads = [next.b, next.c]
        .into_iter()
        .any(|field| Operand(field).register_index() == Some(Register::from_raw(register)));
    reads
        && number_binary_row(next.kind())
        && !super::super::super::uses_plain_operator_row(next.kind(), decoded[consumer])
        && (next.a == register
            || live
                .and_then(|masks| masks.get(consumer + 1))
                .is_some_and(|after| {
                    quench_runtime::compile::liveness::register_dead(after, usize::from(register))
                }))
}

/// The first record after `producer` that names `register`, past only `passed_row`s that are no jump target
/// (`targets`) within `RAW_PASS` records; `None` where a record in between cannot be passed.
fn raw_pass_consumer(
    records: &[RecordDraft],
    targets: &quench_runtime::bitset::BitSet,
    register: u16,
    producer: usize,
) -> Option<usize> {
    let names = |field: u16| field == register || Operand(field).register_index() == Some(Register::from_raw(register));
    let names_record =
        |record: &RecordDraft| names(record.a) || names(record.b) || names(record.c);
    let mut consumer = producer + 1;
    loop {
        let record = records.get(consumer)?;
        if names_record(record) {
            return Some(consumer);
        }
        if consumer - producer > RAW_PASS
            || !passed_row(record.kind())
            || targets.contains(consumer)
        {
            return None;
        }
        consumer += 1;
    }
}

/// Whether `kind` is a plain Number binary row's (`quench_runtime::bytecode::index::BINARY`, `quench_runtime::bytecode::index::NUMERIC_ADD`, `quench_runtime::bytecode::index::NUMERIC_MULTIPLY`):
/// the rows a raw result may feed (`raw_out_link`).
fn number_binary_row(kind: RowKind) -> bool {
    plain_row(kind, quench_runtime::bytecode::index::BINARY)
        || plain_row(kind, quench_runtime::bytecode::index::NUMERIC_ADD)
        || plain_row(kind, quench_runtime::bytecode::index::NUMERIC_MULTIPLY)
}
