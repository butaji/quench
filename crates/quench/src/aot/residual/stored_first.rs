//! The fields a new object stores before anything else may run: on every path from the start of its construction (a
//! constructor's entry, or the successors of a table's allocation), through constant loads, copies and jumps on a
//! value's truthiness (`x ? x : 0`), up to the first instruction of any other kind. Until then nothing reads the
//! object, calls or allocates, so neither a read nor a collection sees those words of the object a construction
//! just made, which its allocation need not zero (`heap_emit`'s construction) and a table need not nil (`table_at`).
//! A table's copies count as the table: a copy into a local slot (`trails::copy`) keeps the object in a frame place
//! the walk tracks, so a store through the local's load stores the table's own field.
use super::bodies::Bodies;
use super::trails::{copy, named_writes};
use quench_runtime::bytecode::{Traits, WideInstruction, for_each_instruction_successor};
use quench_runtime::staged::meaning_residual::{
    is_jump_opcode, is_load_const_opcode, is_move_opcode, is_return_opcode,
};
use quench_runtime::staged::sealed;

/// The object whose stores a walk counts: a constructor's `this`, or the table a table's allocation builds.
#[derive(Clone, Copy)]
enum Holder {
    This,
    Table,
}

/// What every path into a pc has done to the holder: the frame places that hold it (the table's register, and the
/// copies of it), and the fields it stores.
#[derive(Clone, Default, PartialEq)]
struct Held {
    places: Vec<usize>,
    stored: Vec<u32>,
}

/// The elements of `held` that `other` holds too.
fn common<T: Copy + PartialEq>(held: &[T], other: &[T]) -> Vec<T> {
    held.iter().copied().filter(|x| other.contains(x)).collect()
}

impl Held {
    /// What every path into a pc has in common with `other`: the meet of the must-analysis.
    fn meet(&self, other: &Held) -> Held {
        Held {
            places: common(&self.places, &other.places),
            stored: common(&self.stored, &other.stored),
        }
    }

    /// The state after a store of field `atom` into the holder.
    fn stores(&self, atom: u32) -> Held {
        let mut stored = self.stored.clone();
        if !stored.contains(&atom) {
            stored.push(atom);
        }
        Held {
            places: self.places.clone(),
            stored,
        }
    }

    /// The state after `instruction` at a frame of `registers`: a write ends the places it names, and a copy of a
    /// place holds the holder too.
    fn passed(&self, registers: usize, instruction: WideInstruction) -> Held {
        let written = named_writes(registers, instruction);
        let mut places: Vec<usize> = self
            .places
            .iter()
            .copied()
            .filter(|place| !written.contains(place))
            .collect();
        if let Some((dst, src)) = copy(registers, instruction) {
            if self.places.contains(&usize::from(src)) {
                places.push(usize::from(dst));
            }
        }
        Held {
            places,
            stored: self.stored.clone(),
        }
    }
}

/// What one instruction does to the walk's state.
enum Step {
    /// The state the walk goes on from.
    Next(Held),
    /// May read, call or allocate: what every path stored before it is all a path stores first.
    Ends,
}

/// The field `instruction` stores in the holder, if it is a named store to it.
fn stored_atom(instruction: WideInstruction, holder: Holder, places: &[usize]) -> Option<u32> {
    match holder {
        Holder::This => super::heap::this_atom(instruction),
        Holder::Table => super::heap::written_object(instruction)
            .filter(|register| places.contains(&usize::from(*register)))
            .map(|_| instruction.atom_index()),
    }
}

/// Whether `instruction` neither reads, calls nor allocates: a constant load, a jump, or a copy.
fn passes(instruction: WideInstruction, registers: usize) -> bool {
    is_load_const_opcode(instruction)
        || is_move_opcode(instruction)
        || is_jump_opcode(instruction)
        || instruction.op().traits().has(Traits::TRUTHINESS_JUMP)
        || copy(registers, instruction).is_some()
}

fn step(instruction: WideInstruction, holder: Holder, registers: usize, held: &Held) -> Step {
    if instruction.op().traits().has(Traits::OWN_FIELD_WRITE) {
        return stored_atom(instruction, holder, &held.places)
            .map_or(Step::Ends, |atom| Step::Next(held.stores(atom)));
    }
    if passes(instruction, registers) {
        Step::Next(held.passed(registers, instruction))
    } else {
        Step::Ends
    }
}

/// What a constructor's entry does to its fresh `this` (`entry`).
pub(super) struct Entry {
    /// The fields every path stores first.
    pub(super) stored: Vec<u32>,
    /// Whether every path ends at a return: the constructor does nothing to `this` but those stores, so it neither
    /// reads `this` nor lets it reach anything else.
    pub(super) only_stores: bool,
}

/// What a constructor `function` of `bodies` does to its fresh `this` (`entry`).
pub(super) fn entry(bodies: &Bodies, function: u32) -> Entry {
    let code = bodies.code(function);
    let seeds = if code.is_empty() { Vec::new() } else { vec![0] };
    walk(
        code,
        Holder::This,
        bodies.registers(function),
        Held::default(),
        seeds,
    )
}

/// The fields of the table `function` of `bodies` allocates at `pc` that every path from its allocation stores first
/// (module docs). The table's register is the one its allocation defines: a walk reaching the allocation again ends
/// there, as a new table starts. Nothing is stored first where the allocation defines no register.
pub(super) fn table_stored(bodies: &Bodies, function: u32, pc: usize) -> Vec<u32> {
    let code = bodies.code(function);
    let Some(register) = code.get(pc).and_then(|instruction| instruction.defined_register()) else {
        return Vec::new();
    };
    let mut seeds = Vec::new();
    for_each_instruction_successor(pc, code[pc], |target| seeds.push(target));
    let start = Held {
        places: vec![usize::from(register)],
        stored: Vec::new(),
    };
    walk(code, Holder::Table, bodies.registers(function), start, seeds).stored
}

/// The fields of the holder that every path from `seeds` stores first, and whether it does nothing else to it: a
/// forward must-analysis, each pc's state the meet of its predecessors', which only shrinks, so the worklist ends.
fn walk(
    code: &[WideInstruction],
    holder: Holder,
    registers: usize,
    start: Held,
    seeds: Vec<usize>,
) -> Entry {
    let mut only_stores = true;
    let mut entered: Vec<Option<Held>> = vec![None; code.len()];
    let mut first: Option<Held> = None;
    let mut work = seed(&mut entered, seeds, &start);
    while let Some(pc) = work.pop() {
        let Some(held) = entered[pc].clone() else {
            continue;
        };
        match step(code[pc], holder, registers, &held) {
            Step::Ends => {
                only_stores &= is_return_opcode(code[pc]);
                first = Some(first.map_or_else(|| held.clone(), |first| first.meet(&held)));
            }
            Step::Next(next) => for_each_instruction_successor(pc, code[pc], |target| {
                if entered
                    .get_mut(target)
                    .is_some_and(|entry| narrowed(entry, &next))
                {
                    work.push(target);
                }
            }),
        }
    }
    Entry {
        stored: first.unwrap_or_default().stored,
        only_stores,
    }
}

/// Enters each of `seeds` with `start`; the pcs entered, for the worklist.
fn seed(entered: &mut [Option<Held>], seeds: Vec<usize>, start: &Held) -> Vec<usize> {
    seeds
        .into_iter()
        .filter(|&pc| {
            entered
                .get_mut(pc)
                .is_some_and(|entry| narrowed(entry, start))
        })
        .collect()
}

/// Meets `entry` with `held`; whether it changed.
fn narrowed(entry: &mut Option<Held>, held: &Held) -> bool {
    let met = entry
        .as_ref()
        .map_or_else(|| held.clone(), |entry| entry.meet(held));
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
        let bodies = &self.module.analysis.bodies;
        self.stored_words_of(class, entry(bodies, constructor).stored)
    }

    /// The words of the table of `class` allocated at `pc` that the fields stored first cover (`table_stored`). A
    /// function that catches exceptions stores nothing first: a handler may read the table after a store throws.
    pub(super) fn table_stored_words(&self, pc: usize, class: u32) -> Vec<usize> {
        let bodies = &self.module.analysis.bodies;
        let function = self.module.program.function(bodies.origin(self.index));
        if !function.handlers.is_empty() {
            return Vec::new();
        }
        self.stored_words_of(class, table_stored(bodies, self.index, pc))
    }
}
