//! Store-to-load forwarding of `this`'s named fields: a must-available table over a function's control flow. A store
//! of an object pointer to `this.F` makes the pointer available as `F` until a store to `F` by any object, a call, or
//! the end of the function's control; a read of `this.F` where `F` is available is the stored pointer, with no load.
//! The table is built once per function (one bit per forwarded field); the emitter keeps one Cranelift variable per
//! key and defines it at each such store, so the variable holds the stored pointer on every path that reaches a read
//! (the must-analysis guarantees it).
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
    /// The instructions that call, which kill every key (the emitter checks the call sites it emits).
    calls: BitSet,
    /// The keys available on entry to each pc (`BitSet` over `keys`).
    avail: Vec<BitSet>,
}

/// A named field store: the atom it writes, and whether it is a `this` store of an object pointer (it makes the atom).
struct Store {
    atom: u32,
    makes: bool,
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
        let branches_by_table = code
            .iter()
            .any(|i| i.op().control_flow_layout() == ControlFlowLayout::BranchTable);
        if catches || branches_by_table || !this_object {
            return Self::off(n);
        }
        let stores: Vec<Option<Store>> = (0..n).map(|pc| store(code, states, pc)).collect();
        let (keys, makes, kills) = marks(&stores);
        let calls = BitSet::from_fn(n, |pc| {
            code[pc].op().control_flow_layout() == ControlFlowLayout::Call
        });
        let effects = Effects {
            kills: &kills,
            makes: &makes,
            calls: &calls,
            keys: keys.len(),
        };
        let avail = must_available(code, states, keys.len(), &effects);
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
            calls: BitSet::new(len),
            avail: vec![BitSet::new(0); len],
        }
    }

    /// The forwarded fields, by atom: one key each.
    pub(super) fn atoms(&self) -> &[u32] {
        &self.keys
    }

    /// The field a store at `pc` makes available (its atom), if it does.
    pub(super) fn makes(&self, pc: usize) -> Option<u32> {
        self.makes[pc].map(|key| self.keys[key])
    }

    /// Whether `this.atom` is available on entry to `pc`: its variable holds the stored pointer on every path to it.
    pub(super) fn available(&self, pc: usize, atom: u32) -> bool {
        self.keys
            .binary_search(&atom)
            .is_ok_and(|key| self.avail[pc].contains(key))
    }

    /// Whether a call the emitter makes at `pc` is one the table kills at (every call must be, or the function fails).
    pub(super) fn kills_at(&self, pc: usize) -> bool {
        !self.active || self.calls.contains(pc)
    }
}

/// The forwarded fields (`keys`, sorted by atom), and for each pc the key it makes and the key it kills, if any.
fn marks(stores: &[Option<Store>]) -> (Vec<u32>, Vec<Option<usize>>, Vec<Option<usize>>) {
    let mut keys: Vec<u32> = stores
        .iter()
        .flatten()
        .filter(|store| store.makes)
        .map(|store| store.atom)
        .collect();
    keys.sort_unstable();
    keys.dedup();
    let index = |atom: u32| keys.binary_search(&atom).ok();
    let makes = stores
        .iter()
        .map(|store| {
            store
                .as_ref()
                .filter(|s| s.makes)
                .and_then(|s| index(s.atom))
        })
        .collect();
    let kills = stores
        .iter()
        .map(|store| store.as_ref().and_then(|s| index(s.atom)))
        .collect();
    (keys, makes, kills)
}

/// The named field store at `pc`, if it is one: its atom, and whether it stores an object pointer to `this`.
fn store(code: &[WideInstruction], states: &[Option<Vec<Val>>], pc: usize) -> Option<Store> {
    let instruction = code[pc];
    let FieldLookup::Atom { atom, .. } = instruction.field_lookup()? else {
        return None;
    };
    let traits = instruction.op().traits();
    if !(traits.has(Traits::THIS_FIELD_STORE) || traits.has(Traits::NAMED_FIELD_WRITE)) {
        return None;
    }
    // A `this` store names its object by its op (its base is unused).
    let this_store = traits.has(Traits::THIS_FIELD_STORE);
    let kind = states[pc]
        .as_deref()?
        .get(usize::from(instruction.register_a()))?;
    Some(Store {
        atom,
        makes: this_store && pointer(kind),
    })
}

/// The available keys on entry to each pc: a must-analysis from an empty entry, every other reached pc starting full
/// and intersecting its reached predecessors' outputs until nothing changes.
fn must_available(
    code: &[WideInstruction],
    states: &[Option<Vec<Val>>],
    keys: usize,
    effects: &Effects<'_>,
) -> Vec<BitSet> {
    let n = code.len();
    let reached = |pc: usize| states[pc].is_some();
    let preds = predecessors(code, states);
    let mut avail: Vec<BitSet> = (0..n)
        .map(|pc| BitSet::from_fn(keys, |_| pc != 0 && reached(pc)))
        .collect();
    let mut outputs: Vec<BitSet> = (0..n).map(|pc| effects.apply(pc, &avail[pc])).collect();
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
                outputs[pc] = effects.apply(pc, &input);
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

/// What each instruction does to the available keys: the calls kill all, a store kills its field and makes its own.
struct Effects<'a> {
    kills: &'a [Option<usize>],
    makes: &'a [Option<usize>],
    calls: &'a BitSet,
    keys: usize,
}

impl Effects<'_> {
    fn apply(&self, pc: usize, input: &BitSet) -> BitSet {
        if self.calls.contains(pc) {
            return BitSet::new(self.keys);
        }
        let mut out = input.clone();
        if let Some(key) = self.kills[pc] {
            out.remove(key);
        }
        if let Some(key) = self.makes[pc] {
            out.insert(key);
        }
        out
    }
}

/// Whether a kind is an object pointer or `null` (a word, 0 for `null`): the representation a forwarded field holds.
fn pointer(kind: &Val) -> bool {
    matches!(
        kind,
        Val::Object(_) | Val::Ref(_) | Val::Nullish(_) | Val::Null
    )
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
