//! The forward flow of the int32 kinds (`int_kinds`): each pc's kinds of the followed registers,
//! solved over the function's normal control flow, and the kinds one instruction leaves.
use super::*;
use quench_runtime::bitset::BitSet;

/// The most kinds `flow` keeps (pcs times registers): past it a function keeps one per register.
const MOST_FLOW_KINDS: usize = 1 << 20;

/// Each pc's kinds of `followed` before it runs, solved forward over the function's normal
/// control flow from `entry`, the kinds at its start: a pc's kind of a register is the join of
/// what each predecessor leaves in it, every other register read at its one kind in `kinds`.
/// `None` for no register followed or past `MOST_FLOW_KINDS`.
pub(super) fn flow(
    decoded: &[WideInstruction],
    defs: &[Defined],
    constants: &[Value],
    kinds: &[Kind],
    entry: &[Kind],
    followed: &[u16],
    speculate: bool,
) -> Option<Vec<Kind>> {
    let (len, width) = (decoded.len(), followed.len());
    if width == 0 || len.checked_mul(width)? > MOST_FLOW_KINDS {
        return None;
    }
    let mut state = FlowState::entered(len, followed, entry);
    let (mut file, mut out) = (kinds.to_vec(), vec![Kind::Int32; width]);
    while let Some(pc) = state.work.pop() {
        state.queued.remove(pc);
        step(
            decoded[pc],
            defs[pc],
            constants,
            followed,
            &state.at[pc * width..(pc + 1) * width],
            &mut file,
            &mut out,
            speculate,
        );
        quench_runtime::bytecode::for_each_instruction_successor(pc, decoded[pc], |next| {
            state.join(next, &out);
        });
    }
    Some(state.at)
}

/// The forward flow's state: each pc's kinds of the followed registers, which pcs are reached,
/// and the pcs whose kinds still have to flow on.
struct FlowState {
    at: Vec<Kind>,
    width: usize,
    reached: BitSet,
    queued: BitSet,
    work: Vec<usize>,
}

impl FlowState {
    /// The state before any pc runs but the entry: pc 0 holds `entry`'s kinds of the followed registers.
    fn entered(len: usize, followed: &[u16], entry: &[Kind]) -> Self {
        let width = followed.len();
        let mut at = vec![Kind::Int32; len * width];
        for (slot, &register) in followed.iter().enumerate() {
            at[slot] = entry
                .get(usize::from(register))
                .copied()
                .unwrap_or(Kind::Tagged);
        }
        let mut state = Self {
            at,
            width,
            reached: BitSet::new(len),
            queued: BitSet::new(len),
            work: vec![0],
        };
        state.reached.insert(0);
        state.queued.insert(0);
        state
    }

    /// Joins the kinds `out` leaves into `next`'s, queuing `next` where they change.
    fn join(&mut self, next: usize, out: &[Kind]) {
        let width = self.width;
        let Some(slot) = self.at.get_mut(next * width..(next + 1) * width) else {
            return;
        };
        let mut changed = self.reached.insert(next);
        if changed {
            slot.copy_from_slice(out);
        }
        for (kind, &left) in slot.iter_mut().zip(out) {
            if left > *kind {
                *kind = left;
                changed = true;
            }
        }
        if changed && !self.queued.contains(next) {
            self.queued.insert(next);
            self.work.push(next);
        }
    }
}

/// `out`, the kinds of `followed` after `instruction` (which writes `defined`), from `before`,
/// theirs before it; `file` holds every other register's one kind. Its single result register
/// takes the kind it defines, and every other register it writes is `Tagged`.
#[allow(clippy::too_many_arguments)]
fn step(
    instruction: WideInstruction,
    (defined, single): Defined,
    constants: &[Value],
    followed: &[u16],
    before: &[Kind],
    file: &mut [Kind],
    out: &mut [Kind],
    speculate: bool,
) {
    out.copy_from_slice(before);
    for (slot, &register) in followed
        .iter()
        .enumerate()
        .filter(|(_, register)| defined.contains(usize::from(**register)))
    {
        out[slot] = if single == Some(register) {
            for (&register, &kind) in followed.iter().zip(before) {
                file[usize::from(register)] = kind;
            }
            kind_of(instruction, constants, file, speculate)
        } else {
            Kind::Tagged
        };
    }
}
