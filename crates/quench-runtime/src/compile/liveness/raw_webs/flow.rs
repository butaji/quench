//! Sparse basic-block CSR flow for raw value webs.

use super::*;

/// Sparse CSR storage of live-in web nodes at basic-block leaders only.
pub(super) struct BlockEntries {
    starts: Vec<u32>,
    regs: Vec<u16>,
    nodes: Vec<u32>,
}

impl BlockEntries {
    /// Allocates one node per `(leader_pc, live_register)` pair, aborting if `NODE_BUDGET` is exceeded.
    pub(super) fn build(
        live: &[RegisterSet],
        leaders: &BitSet,
        registers: usize,
        classes: &mut Classes,
    ) -> Option<Self> {
        let mut starts = Vec::with_capacity(live.len() + 1);
        let mut regs = Vec::new();
        let mut nodes = Vec::new();
        for (pc, set) in live.iter().enumerate() {
            starts.push(regs.len() as u32);
            if !leaders.contains(pc) {
                continue;
            }
            for register in set.members().take_while(|&r| r < registers) {
                regs.push(register as u16);
                nodes.push(classes.add());
            }
            if classes.len() > NODE_BUDGET {
                return None;
            }
        }
        starts.push(regs.len() as u32);
        Some(Self { starts, regs, nodes })
    }

    pub(super) fn at(&self, pc: usize) -> (&[u16], &[u32]) {
        if pc + 1 >= self.starts.len() {
            return (&[], &[]);
        }
        let range = self.starts[pc] as usize..self.starts[pc + 1] as usize;
        (&self.regs[range.clone()], &self.nodes[range])
    }
}

/// Inputs shared across `webs` construction and walking.
pub(super) struct WebsQuery<'a> {
    pub(super) function: &'a Function,
    pub(super) successors: &'a Successors,
    pub(super) live: &'a [RegisterSet],
    pub(super) transfers: &'a [(RegisterSet, RegisterSet)],
    pub(super) constant_neutral: &'a dyn Fn(usize) -> bool,
    pub(super) returns_wide: bool,
    pub(super) rewritten: bool,
    pub(super) compute_raw_live: bool,
}

/// Mutable state threaded across instructions during web construction.
pub(super) struct WalkState<'a> {
    pub(super) classes: &'a mut Classes,
    pub(super) entries: &'a BlockEntries,
    pub(super) leaders: &'a BitSet,
    pub(super) live: &'a [RegisterSet],
    pub(super) successors: &'a Successors,
    pub(super) transfers: &'a [(RegisterSet, RegisterSet)],
    pub(super) constant_neutral: &'a dyn Fn(usize) -> bool,
    pub(super) returns_wide: bool,
    pub(super) rewritten: bool,
    pub(super) registers: usize,
    pub(super) current: Vec<Option<u32>>,
    pub(super) active: RegisterSet,
    pub(super) defined: Vec<Option<u32>>,
    pub(super) changes: Option<Vec<(u32, u16, u32)>>,
}

impl<'a> WalkState<'a> {
    pub(super) fn new(
        q: &WebsQuery<'a>,
        classes: &'a mut Classes,
        entries: &'a BlockEntries,
        leaders: &'a BitSet,
        registers: usize,
    ) -> Self {
        let count = q.function.code.len();
        Self {
            classes,
            entries,
            leaders,
            live: &q.live[..count],
            successors: q.successors,
            transfers: q.transfers,
            constant_neutral: q.constant_neutral,
            returns_wide: q.returns_wide,
            rewritten: q.rewritten,
            registers,
            current: vec![None; registers],
            active: RegisterSet::default(),
            defined: vec![None; registers],
            changes: q.compute_raw_live.then(|| Vec::with_capacity(count)),
        }
    }
}

/// The entry writes Values: every live-in node at the entry is boxed.
pub(super) fn box_entry_values(classes: &mut Classes, entries: &BlockEntries) {
    for &node in entries.at(0).1 {
        classes.mark_boxed(node);
    }
}

/// Loads `current` and `active` from the sparse CSR entry list when entering a leader `pc`.
pub(super) fn apply_block_entry(
    entries: &BlockEntries,
    pc: usize,
    current: &mut [Option<u32>],
    active: &mut RegisterSet,
) {
    for reg in active.members() {
        current[reg] = None;
    }
    *active = RegisterSet::default();
    let (regs, nodes) = entries.at(pc);
    for (&reg, &node) in regs.iter().zip(nodes) {
        current[reg as usize] = Some(node);
        active.insert(reg as usize);
    }
}

/// Transitions `current` and `active` across an interior fallthrough edge `pc -> next_pc`.
pub(super) fn advance_fallthrough(
    state: &mut WalkState<'_>,
    next_pc: usize,
    defs: RegisterSet,
) {
    let registers = state.registers;
    let live_next = state.live[next_pc];
    for reg in (state.active & !live_next).members() {
        state.current[reg] = None;
    }
    state.active &= live_next;
    for reg in (defs & live_next).members().take_while(|&r| r < registers) {
        if let Some(node) = state.defined[reg] {
            set_active(state, next_pc, reg, node);
        }
    }
    for reg in (live_next & !defs & !state.active)
        .members()
        .take_while(|&r| r < registers)
    {
        let node = state.classes.add();
        set_active(state, next_pc, reg, node);
    }
}

fn set_active(state: &mut WalkState<'_>, next_pc: usize, reg: usize, node: u32) {
    state.current[reg] = Some(node);
    state.active.insert(reg);
    if let Some(changes) = state.changes.as_mut() {
        changes.push((next_pc as u32, reg as u16, node));
    }
}

/// Connects outgoing register nodes at block terminator `pc` to each successor leader's entry nodes.
pub(super) fn union_terminator(state: &mut WalkState<'_>, pc: usize) {
    for (successor, _) in state.successors.at(pc) {
        let (regs, nodes) = state.entries.at(successor);
        for (&reg, &next_node) in regs.iter().zip(nodes) {
            if let Some(node) = state.defined[reg as usize].or(state.current[reg as usize]) {
                state.classes.union(node, next_node);
            }
        }
    }
}

/// Rebuilds per-pc `raw_live` masks from block entries and interior fallthrough change records.
pub(super) fn reconstruct_raw_live(
    count: usize,
    registers: usize,
    classes: &mut Classes,
    entries: &BlockEntries,
    leaders: &BitSet,
    live: &[RegisterSet],
    changes: &[(u32, u16, u32)],
) -> Vec<RegisterSet> {
    let mut current = vec![None; registers];
    let mut active = RegisterSet::default();
    let mut raw_live = vec![RegisterSet::default(); count];
    let mut cursor = 0usize;
    for (pc, set) in live[..count].iter().enumerate() {
        if leaders.contains(pc) {
            apply_block_entry(entries, pc, &mut current, &mut active);
        }
        while let Some(&(c_pc, reg, node)) = changes.get(cursor)
            && c_pc as usize == pc
        {
            current[reg as usize] = Some(node);
            active.insert(reg as usize);
            cursor += 1;
        }
        for reg in set.members().take_while(|&r| r < registers) {
            if current[reg].is_some_and(|node| !classes.is_boxed(node)) {
                raw_live[pc].insert(reg);
            }
        }
    }
    raw_live
}
