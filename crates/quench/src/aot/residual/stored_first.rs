//! The fields a constructor stores to its fresh `this` before anything else may run: on every path from its entry,
//! through constant loads, copies and jumps on a value's truthiness (`x ? x : 0`), up to the first instruction of any
//! other kind. Until then nothing reads `this`, calls or allocates, so neither a read nor a collection sees those words
//! of the object a construction just made, which its allocation need not zero (`heap_emit`'s construction).
use quench_runtime::bytecode::{Traits, WideInstruction, for_each_instruction_successor};
use quench_runtime::staged::meaning_residual::{
    is_jump_opcode, is_load_const_opcode, is_move_opcode, is_return_opcode,
};
use quench_runtime::staged::sealed;

/// What one instruction of a constructor's entry does to the fields stored so far.
enum Step {
    /// Stores field `atom` of `this`.
    Stores(u32),
    /// Passes them on: a constant load, a copy or a jump.
    Passes,
    /// May read, call or allocate: what every path stored before it is all a path stores first.
    Ends,
}

fn step(instruction: WideInstruction) -> Step {
    let traits = instruction.op().traits();
    if traits.has(Traits::OWN_FIELD_WRITE) {
        return super::heap::this_atom(instruction).map_or(Step::Ends, Step::Stores);
    }
    let passes = is_load_const_opcode(instruction)
        || is_move_opcode(instruction)
        || is_jump_opcode(instruction)
        || traits.has(Traits::TRUTHINESS_JUMP);
    if passes { Step::Passes } else { Step::Ends }
}

/// What a constructor's entry does to its fresh `this` (`entry`).
pub(super) struct Entry {
    /// The fields every path stores first.
    pub(super) stored: Vec<u32>,
    /// Whether every path ends at a return: the constructor does nothing to `this` but those stores, so it neither
    /// reads `this` nor lets it reach anything else.
    pub(super) only_stores: bool,
}

/// The fields of `this` that every path from the entry of `code` stores first (module docs), and whether it does
/// nothing else to `this`: a forward must-analysis, each pc's set the intersection of its predecessors', which only
/// shrinks, so the worklist ends.
pub(super) fn entry(code: &[WideInstruction]) -> Entry {
    let mut only_stores = true;
    let mut entered: Vec<Option<Vec<u32>>> = vec![None; code.len()];
    let mut first: Option<Vec<u32>> = None;
    let mut work = Vec::new();
    if !code.is_empty() {
        entered[0] = Some(Vec::new());
        work.push(0);
    }
    while let Some(pc) = work.pop() {
        let mut stored = entered[pc].clone().unwrap_or_default();
        match step(code[pc]) {
            Step::Stores(atom) if !stored.contains(&atom) => stored.push(atom),
            Step::Stores(_) | Step::Passes => {}
            Step::Ends => {
                only_stores &= is_return_opcode(code[pc]);
                first = Some(meet(first, &stored));
                continue;
            }
        }
        for_each_instruction_successor(pc, code[pc], |target| {
            if entered
                .get_mut(target)
                .is_some_and(|entry| narrowed(entry, &stored))
            {
                work.push(target);
            }
        });
    }
    Entry {
        stored: first.unwrap_or_default(),
        only_stores,
    }
}

/// The fields both `held` (none yet where `None`) and `stored` hold.
fn meet(held: Option<Vec<u32>>, stored: &[u32]) -> Vec<u32> {
    match held {
        None => stored.to_vec(),
        Some(mut held) => {
            held.retain(|atom| stored.contains(atom));
            held
        }
    }
}

/// Meets `entry` with `stored`; whether it changed.
fn narrowed(entry: &mut Option<Vec<u32>>, stored: &[u32]) -> bool {
    let met = meet(entry.clone(), stored);
    let changed = entry.as_ref() != Some(&met);
    *entry = Some(met);
    changed
}

impl super::emit::Emitter<'_, '_> {
    /// The words of a new object of `class` that `constructor` stores first (`stored_first`), each whole: a field held
    /// in part of its word (an int32, a boolean) leaves the rest unwritten, which the marking reads.
    pub(super) fn stored_words(&self, class: u32, constructor: u32) -> Vec<usize> {
        let analysis = &self.module.analysis;
        entry(analysis.bodies.code(constructor))
            .stored
            .into_iter()
            .filter_map(|atom| analysis.facts.field(class, atom))
            .map(|(index, kind)| (analysis.field_offset(class, index), kind))
            .filter(|(offset, kind)| {
                super::object_emit::place(*offset, kind).is_ok_and(|place| {
                    matches!(place.held, sealed::Held::Word | sealed::Held::Float64)
                })
            })
            .map(|(offset, _)| offset / super::heap::FIELD_BYTES)
            .collect()
    }
}
