//! The fields a new object stores before anything else may run: on every path from the start of its construction (a
//! constructor's entry, or the successors of a table's allocation), through constant loads, copies and jumps on a
//! value's truthiness (`x ? x : 0`), up to the first instruction of any other kind. Until then nothing reads the
//! object, calls or allocates, so neither a read nor a collection sees those words of the object a construction
//! just made, which its allocation need not zero (`heap_emit`'s construction) and a table need not nil (`table_at`).
use quench_runtime::bytecode::{Register, Traits, WideInstruction, for_each_instruction_successor};
use quench_runtime::staged::meaning_residual::{
    is_jump_opcode, is_load_const_opcode, is_move_opcode, is_return_opcode,
};
use quench_runtime::staged::sealed;

/// The object whose stores a walk counts: a constructor's `this`, or the register a table's allocation defines.
#[derive(Clone, Copy)]
enum Holder {
    This,
    Table(Register),
}

/// What one instruction of a walk does to the fields stored so far.
enum Step {
    /// Stores field `atom` of the holder.
    Stores(u32),
    /// Passes them on: a constant load, a copy or a jump, none of which redefines the holder.
    Passes,
    /// May read, call or allocate: what every path stored before it is all a path stores first.
    Ends,
}

/// The field `instruction` stores in the holder, if it is a named store to it.
fn stored_atom(instruction: WideInstruction, holder: Holder) -> Option<u32> {
    match holder {
        Holder::This => super::heap::this_atom(instruction),
        Holder::Table(register) => (super::heap::written_object(instruction) == Some(register))
            .then(|| instruction.atom_index()),
    }
}

fn step(instruction: WideInstruction, holder: Holder) -> Step {
    let traits = instruction.op().traits();
    if traits.has(Traits::OWN_FIELD_WRITE) {
        return stored_atom(instruction, holder).map_or(Step::Ends, Step::Stores);
    }
    let passes = is_load_const_opcode(instruction)
        || is_move_opcode(instruction)
        || is_jump_opcode(instruction)
        || traits.has(Traits::TRUTHINESS_JUMP);
    let redefines = matches!(holder, Holder::Table(register) if instruction.defined_register() == Some(register));
    if passes && !redefines {
        Step::Passes
    } else {
        Step::Ends
    }
}

/// What a walk leaves of its object: the fields every path stores first, and whether it does nothing else to it.
pub(super) struct Entry {
    /// The fields every path stores first.
    pub(super) stored: Vec<u32>,
    /// Whether every path ends at a return: the constructor does nothing to `this` but those stores, so it neither
    /// reads `this` nor lets it reach anything else.
    pub(super) only_stores: bool,
}

/// What a constructor's entry does to its fresh `this` (`entry`).
pub(super) fn entry(code: &[WideInstruction]) -> Entry {
    let seeds = if code.is_empty() { Vec::new() } else { vec![0] };
    walk(code, Holder::This, seeds)
}

/// The fields of a table allocated at `pc` that every path from its allocation stores first (module docs). The
/// table's register is the one its allocation defines: a walk reaching the allocation again ends there, as a new
/// table starts. Nothing is stored first where the allocation defines no register.
pub(super) fn table_stored(code: &[WideInstruction], pc: usize) -> Vec<u32> {
    let Some(register) = code
        .get(pc)
        .and_then(|instruction| instruction.defined_register())
    else {
        return Vec::new();
    };
    let mut seeds = Vec::new();
    for_each_instruction_successor(pc, code[pc], |target| seeds.push(target));
    walk(code, Holder::Table(register), seeds).stored
}

/// The fields of the holder that every path from `seeds` stores first, and whether it does nothing else to it: a
/// forward must-analysis, each pc's set the intersection of its predecessors', which only shrinks, so the worklist
/// ends.
fn walk(code: &[WideInstruction], holder: Holder, seeds: Vec<usize>) -> Entry {
    let mut only_stores = true;
    let mut entered: Vec<Option<Vec<u32>>> = vec![None; code.len()];
    let mut first: Option<Vec<u32>> = None;
    let mut work = seed(&mut entered, seeds);
    while let Some(pc) = work.pop() {
        let mut stored = entered[pc].clone().unwrap_or_default();
        match step(code[pc], holder) {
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

/// Enters each of `seeds` with no field stored; the pcs entered, for the worklist.
fn seed(entered: &mut [Option<Vec<u32>>], seeds: Vec<usize>) -> Vec<usize> {
    seeds
        .into_iter()
        .filter(|&pc| {
            entered
                .get_mut(pc)
                .is_some_and(|entry| narrowed(entry, &[]))
        })
        .collect()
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
    /// The words of a new object of `class` holding the fields `atoms` (`stored_first`), each whole: a field held
    /// in part of its word (an int32, a boolean) leaves the rest unwritten, which the marking reads.
    pub(super) fn stored_words_of(&self, class: u32, atoms: Vec<u32>) -> Vec<usize> {
        let analysis = &self.module.analysis;
        atoms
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

    /// The words of a new object of `class` that `constructor` stores first.
    pub(super) fn stored_words(&self, class: u32, constructor: u32) -> Vec<usize> {
        let code = self.module.analysis.bodies.code(constructor);
        self.stored_words_of(class, entry(code).stored)
    }

    /// The words of the table of `class` allocated at `pc` that the fields stored first cover (`table_stored`). A
    /// function that catches exceptions stores nothing first: a handler may read the table after a store throws.
    pub(super) fn table_stored_words(&self, pc: usize, class: u32) -> Vec<usize> {
        let bodies = &self.module.analysis.bodies;
        let function = self.module.program.function(bodies.origin(self.index));
        if !function.handlers.is_empty() {
            return Vec::new();
        }
        self.stored_words_of(class, table_stored(bodies.code(self.index), pc))
    }
}
