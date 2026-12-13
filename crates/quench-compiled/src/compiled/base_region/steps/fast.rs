//! The fast arms of an instruction's run: a heap row that answers the instruction when its proof holds, laid
//! out ahead of the helper step that is its miss (`plan_fast`, `behind`), and the `typeof` answer of a Number operand
//! (`number_typeof`).

use super::*;
use crate::compiled::Refusal;

/// The word a `typeof` fast arm answers for any Number, which an operand held in a pinned register or an
/// int slot always is: the fact is the operand's representation, proved once where it was defined.
#[quench_macros::test_visible]
pub(super) fn number_typeof(fast: Heap, names: u64) -> Option<u64> {
    let index = quench_runtime::staged::value::language_typeof_index(
        quench_runtime::staged::value::language::NUMBER,
    )?;
    match fast {
        // SAFETY: the table is the compiling VM's (`Known::typeof_names`), whose strings the VM roots.
        Heap::TypeofString => Some(unsafe { (names as *const u64).add(index as usize).read() }),
        Heap::TypeofIndex => Some(Value::integer(index as i32).to_bits()),
        Heap::TypeofIs {
            index: tested,
            negated,
        } => Some(Value::boolean((u64::from(tested) == index) != negated).to_bits()),
        _ => None,
    }
}

/// The run of a fast arm at `pc`: the heap row `fast` over the operands' places, whose hit hops past
/// the rest of the run to the next instruction (to the completion where the instruction returns its
/// result), and behind it the slow arm (`slow`: the helper step) the row leaves into where its proof
/// fails, or, with none (`Step::Guard`), the leave at `pc` the row's own miss makes. A row that reads a
/// word of its operand's frame slot (`Heap::reads_frame_word`) with an operand held outside it has the
/// slow arm alone, or the leave, or, where the operand is a Number its representation proves, the constant
/// the arm answers for one (`number_typeof`); so does a result held outside its frame slot. An append's
/// frame slot is its array's, a Number element read from wherever it lives; any other arm writes its
/// destination's.
#[quench_macros::test_visible]
pub(super) fn plan_fast(
    decoded: &Decoded,
    fast: Heap,
    layout: &Layout,
    pc: u32,
    slow: Option<Planned>,
    helpers: LaneHelpers,
) -> Result<Planned, Refusal> {
    let operands = fast_operands(decoded, layout, fast);
    let ((read, _), (written, _), (second, _)) = operands;
    if written != Place::Mem {
        return slow.map_or_else(|| leave(pc), Ok);
    }
    if let Some(planned) = number_typeof_plan(decoded, fast, layout, pc, read, helpers) {
        return planned;
    }
    if (read != Place::Mem || second != Place::Mem) && fast.reads_frame_word() {
        return slow.map_or_else(|| leave(pc), Ok);
    }
    let (row, holes) = fast_row(decoded, layout, fast, operands);
    fast_heap_run(decoded, row, holes, pc, slow)
}

/// `fast` with the run `slow` laid out behind it: the slow run's parts follow the fast row, so the
/// parts that name another part of their run are renumbered past it.
pub fn behind(mut fast: Planned, mut slow: Planned) -> Planned {
    let (lead, tail) = (
        std::mem::take(&mut slow.pre),
        std::mem::take(&mut slow.post),
    );
    fast.owned = std::mem::take(&mut slow.owned);
    fast.post = lead
        .into_iter()
        .chain(std::iter::once(slow))
        .chain(tail)
        .map(|mut part| {
            part.branch = part.branch.map(|branch| match branch {
                Branch::Part(index) => Branch::Part(index + 1),
                pc @ Branch::Pc(_) => pc,
            });
            part.cold = true;
            part
        })
        .collect();
    fast
}
