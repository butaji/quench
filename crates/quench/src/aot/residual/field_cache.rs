//! Store-to-load forwarding of `this`'s named fields: a must-available table over a function's control flow. A store
//! of an object pointer to `this.F` makes the pointer available as `F` until a store to `F` by any object, a call, or
//! the end of the function's control; a read of `this.F` where `F` is available is the stored pointer, with no load.
//! The table is built once per function (structure of arrays over its keys, one bit per forwarded field); the emitter
//! keeps one Cranelift variable per key and defines it at each such store, so the available variable holds the
//! stored pointer on every path that reaches the read (the must-analysis guarantees it).
use super::kinds::Val;
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{ControlFlowLayout, FieldLookup, Traits, WideInstruction};

/// The table of one function: its forwarded fields (`keys`, by atom) and the available set on entry to each pc.
pub(super) struct FieldCache {
    /// Whether any field is forwarded: a table with none kills nothing it must.
    active: bool,
    keys: Vec<u32>,
    /// The key a store at pc makes available, if it stores an object pointer to `this`.
    makes: Vec<Option<usize>>,
    /// Whether the instruction at pc is a call, which kills every key (the emitter checks the call sites it emits).
    calls: Vec<bool>,
    /// The keys available on entry to each pc (`BitSet` over `keys`); empty where the table is off.
    avail: Vec<BitSet>,
}

impl FieldCache {
    /// The table of a function whose instructions are `code` with kinds `states` (`None` where unreached). A function
    /// that catches or branches by table is not forwarded: its successors are not all known here.
    pub(super) fn of(
        code: &[WideInstruction],
        states: &[Option<Vec<Val>>],
        this_object: bool,
        catches: bool,
    ) -> Self {
        let n = code.len();
        let empty = || Self::off(n);
        let branches_by_table = code
            .iter()
            .any(|i| i.op().control_flow_layout() == ControlFlowLayout::BranchTable);
        if catches || branches_by_table || !this_object {
            return empty();
        }
        let stored = |pc: usize| -> Option<(u32, bool)> {
            let instruction = code[pc];
            let FieldLookup::Atom { atom, .. } = instruction.field_lookup()? else {
                return None;
            };
            let traits = instruction.op().traits();
            // A `this` store names its object by its op (its base is unused).
            let this_store = traits.has(Traits::THIS_FIELD_STORE);
            (traits.has(Traits::THIS_FIELD_STORE) || traits.has(Traits::NAMED_FIELD_WRITE))
                .then_some((atom, this_store))
        };
        let mut keys: Vec<u32> = (0..n)
            .filter(|pc| states[*pc].is_some())
            .filter_map(|pc| {
                let (atom, this_store) = stored(pc)?;
                let kind = states[pc]
                    .as_deref()?
                    .get(usize::from(code[pc].register_a()))?;
                (this_store && pointer(kind)).then_some(atom)
            })
            .collect();
        keys.sort_unstable();
        keys.dedup();
        let index = |atom: u32| keys.binary_search(&atom).ok();
        let makes: Vec<Option<usize>> = (0..n)
            .map(|pc| {
                let (atom, this_store) = stored(pc).filter(|_| states[pc].is_some())?;
                let kind = states[pc]
                    .as_deref()?
                    .get(usize::from(code[pc].register_a()))?;
                (this_store && pointer(kind)).then(|| index(atom)).flatten()
            })
            .collect();
        let kills: Vec<Option<usize>> = (0..n)
            .map(|pc| stored(pc).and_then(|(atom, _)| index(atom)))
            .collect();
        let calls: Vec<bool> = code
            .iter()
            .map(|i| i.op().control_flow_layout() == ControlFlowLayout::Call)
            .collect();
        let successors: Vec<Vec<usize>> = (0..n).map(|pc| successors(code, pc)).collect();
        let transfer = |pc: usize, input: &BitSet| -> BitSet {
            if calls[pc] {
                return BitSet::new(keys.len());
            }
            let mut out = input.clone();
            if let Some(key) = kills[pc] {
                out.remove(key);
            }
            if let Some(key) = makes[pc] {
                out.insert(key);
            }
            out
        };
        // Must-analysis: entry is empty, every other reached pc starts full and intersects its predecessors' outputs.
        let mut avail: Vec<BitSet> = (0..n)
            .map(|pc| BitSet::from_fn(keys.len(), |_| pc != 0 && states[pc].is_some()))
            .collect();
        let mut outputs: Vec<BitSet> = (0..n).map(|pc| transfer(pc, &avail[pc])).collect();
        let mut changed = true;
        while changed {
            changed = false;
            for pc in 0..n {
                if states[pc].is_none() {
                    continue;
                }
                let preds: Vec<usize> = (0..n)
                    .filter(|q| states[*q].is_some() && successors[*q].contains(&pc))
                    .collect();
                let input = if pc == 0 {
                    BitSet::new(keys.len())
                } else {
                    BitSet::from_fn(keys.len(), |key| {
                        preds.iter().all(|q| outputs[*q].contains(key))
                    })
                };
                if input != avail[pc] {
                    avail[pc] = input.clone();
                    outputs[pc] = transfer(pc, &input);
                    changed = true;
                }
            }
        }
        Self {
            active: !keys.is_empty(),
            keys,
            makes,
            calls,
            avail,
        }
    }

    /// A table that forwards nothing over `len` pcs: the emitter's fallback when a call it cannot summarize is emitted.
    pub(super) fn off(len: usize) -> Self {
        Self {
            active: false,
            keys: Vec::new(),
            makes: vec![None; len],
            calls: vec![false; len],
            avail: vec![BitSet::new(0); len],
        }
    }

    /// The forwarded fields, by atom: one key each.
    pub(super) fn atoms(&self) -> &[u32] {
        &self.keys
    }

    /// The key index of the forwarded field `atom`, if it is one.
    pub(super) fn key(&self, atom: u32) -> Option<usize> {
        self.keys.binary_search(&atom).ok()
    }

    /// The field a store at `pc` makes available (its atom), if it does.
    pub(super) fn makes(&self, pc: usize) -> Option<u32> {
        self.makes[pc].map(|key| self.keys[key])
    }

    /// Whether `this.atom` is available on entry to `pc`: its variable holds the stored pointer on every path to it.
    pub(super) fn available(&self, pc: usize, atom: u32) -> bool {
        self.key(atom)
            .is_some_and(|key| self.avail[pc].contains(key))
    }

    /// Whether a call the emitter makes at `pc` is one the table kills at (every call must be, or the function fails).
    pub(super) fn kills_at(&self, pc: usize) -> bool {
        !self.active || self.calls[pc]
    }
}

/// Whether a kind is an object pointer or `null` (a word, 0 for `null`): the representation a forwarded field holds.
fn pointer(kind: &Val) -> bool {
    matches!(kind, Val::Object(_) | Val::Ref(_) | Val::Nullish(_) | Val::Null)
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
