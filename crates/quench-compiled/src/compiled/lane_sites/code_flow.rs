//! The control flow of a unit's code the lane sites read: where jumps enter, and the definition a callee register takes.
use quench_runtime::vm::global_facts::{GlobalRead, GlobalReads};

/// PCs where control may arrive through a branch, an exception or a resumed return.
#[quench_macros::test_visible]
pub(super) fn branch_targets(
    handlers: &[quench_runtime::bytecode::Handler],
    code: &[quench_runtime::bytecode::WideInstruction],
) -> quench_runtime::bitset::BitSet {
    let mut entered = quench_runtime::bitset::BitSet::new(code.len());
    for handler in handlers {
        entered.insert_growing(handler.target as usize);
        if let Some(target) = handler.return_target {
            entered.insert_growing(target as usize);
        }
    }
    for (pc, instruction) in code.iter().enumerate() {
        quench_runtime::bytecode::for_each_instruction_successor(pc, *instruction, |successor| {
            if successor != pc + 1 {
                entered.insert_growing(successor);
            }
        });
    }
    entered
}

/// Follow the call's value back through register copies within its basic block.
/// A method site's receiver does not define the method it looks up.
#[quench_macros::test_visible]
pub(super) fn straight_definition(
    code: &[quench_runtime::bytecode::WideInstruction],
    entered: &quench_runtime::bitset::BitSet,
    call: usize,
) -> Option<usize> {
    use quench_runtime::staged::{meaning, meaning_facts, row_facts::RowFacts};
    let instruction = code[call].split_return().0;
    if !RowFacts::of(instruction).plain_call {
        return None;
    }
    let mut source = instruction.register_b();
    for pc in (0..call).rev() {
        if entered.contains(pc + 1) {
            return None;
        }
        let writer = code[pc];
        if !writer.written_registers().any(|reg| reg == source) {
            continue;
        }
        if writer.result_flags() == 0
            && let Some(copied) =
                meaning_facts::copied_register(meaning::performed(writer).as_ref())
        {
            source = copied;
        } else {
            return Some(pc);
        }
    }
    None
}

/// A folded native member holds the preceding global object only when the
/// two reads depend on the same stable cell. PCs already index the read table.
pub(super) fn held_object(reads: &GlobalReads, pc: usize, read: GlobalRead) -> bool {
    let GlobalRead::Stable { fact, .. } = read else {
        return false;
    };
    match reads.get(&(pc + 1)) {
        Some(GlobalRead::NativeMember { cell: Some(cell), .. }) => cell.fact == fact,
        Some(GlobalRead::HostIntrinsic {
            cell: Some(cell),
            from_capture: false,
            ..
        }) => cell.fact == fact,
        _ => false,
    }
}
