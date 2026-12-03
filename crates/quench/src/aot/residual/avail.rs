//! The must-available analysis the residual forwarding tables share (`field_cache`, `array_cache`): the keys available on
//! entry to each pc, a must-analysis over the reached control flow. Each table gives its own transfer function.
use super::kinds::Val;
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{ControlFlowLayout, WideInstruction};

/// The keys available on entry to each pc: a must-analysis from an empty entry, every other reached pc starting full
/// and intersecting its reached predecessors' outputs until nothing changes. `transfer` gives a pc's output for an
/// input over `keys` keys.
pub(super) fn must_available(
    code: &[WideInstruction],
    states: &[Option<Vec<Val>>],
    keys: usize,
    transfer: impl Fn(usize, &BitSet) -> BitSet,
) -> Vec<BitSet> {
    let n = code.len();
    let reached = |pc: usize| states[pc].is_some();
    let preds = predecessors(code, states);
    let mut avail: Vec<BitSet> = (0..n)
        .map(|pc| BitSet::from_fn(keys, |_| pc != 0 && reached(pc)))
        .collect();
    let mut outputs: Vec<BitSet> = (0..n).map(|pc| transfer(pc, &avail[pc])).collect();
    let mut changed = true;
    while changed {
        changed = false;
        for pc in (0..n).filter(|pc| reached(*pc)) {
            let input = match pc {
                0 => BitSet::new(keys),
                _ => BitSet::from_fn(keys, |key| {
                    preds[pc].iter().all(|q| outputs[*q].contains(key))
                }),
            };
            if input != avail[pc] {
                outputs[pc] = transfer(pc, &input);
                avail[pc] = input;
                changed = true;
            }
        }
    }
    avail
}

/// The reached predecessors of each pc.
fn predecessors(code: &[WideInstruction], states: &[Option<Vec<Val>>]) -> Vec<Vec<usize>> {
    let mut preds: Vec<Vec<usize>> = vec![Vec::new(); code.len()];
    for pc in (0..code.len()).filter(|pc| states[*pc].is_some()) {
        for next in successors(code, pc) {
            preds[next].push(pc);
        }
    }
    preds
}

/// The successors of the instruction at `pc` that the emitter continues to (none where it returns).
pub(super) fn successors(code: &[WideInstruction], pc: usize) -> Vec<usize> {
    let (instruction, returning) = code[pc].split_return();
    if returning {
        return Vec::new();
    }
    let next = (pc + 1 < code.len()).then_some(pc + 1);
    match instruction.op().control_flow_layout() {
        ControlFlowLayout::Jump => vec![instruction.jump_target() as usize],
        ControlFlowLayout::ConditionalJump => next
            .into_iter()
            .chain([instruction.jump_target() as usize])
            .collect(),
        ControlFlowLayout::Terminal => Vec::new(),
        ControlFlowLayout::Fallthrough | ControlFlowLayout::Call => next.into_iter().collect(),
        ControlFlowLayout::BranchTable => Vec::new(),
    }
}
