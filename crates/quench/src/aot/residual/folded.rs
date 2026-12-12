//! The analysis of folded bodies (`Bodies::folded`), read off the analysis they fold where that is what solving them
//! gives. A folded read loads the int32 constant that every store of its capture holds, so its register takes the
//! value the read gave and the heap's facts stay. Each state then loses the home (`heap::capture_home`) of each capture
//! the code no longer accesses. A read also does three things the constant load does not, and where one of them
//! matters the folded bodies are solved again:
//! - it sets its capture's home, which matters where another access keeps the capture;
//! - it may relate the home to a register (`trails`);
//! - it boxes the environments on its way (`heap::boxed`), which matters where no other access boxes them.
use super::bodies::Bodies;
use super::heap::{self, Facts};
use super::kinds::{Analysis, FunctionKinds};
use quench_runtime::ResidualProgram;
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{Traits, WideInstruction};

/// The analysis of `bodies`, the folding of `first`'s.
pub(super) fn analysis(program: &ResidualProgram, first: Analysis, bodies: Bodies) -> Analysis {
    match projected(program, &first, &bodies) {
        Some(functions) => Analysis {
            bodies,
            functions,
            ..first
        },
        None => {
            let run = first.facts.run.clone();
            super::kinds::analyze_bodies(program, bodies, &mut Vec::new(), &run).unwrap_or(first)
        }
    }
}

/// `first`'s kinds with the homes of the captures `bodies` no longer access dropped; `None` where a folded read did
/// something the constant load does not.
fn projected(
    program: &ResidualProgram,
    first: &Analysis,
    bodies: &Bodies,
) -> Option<Vec<Option<FunctionKinds>>> {
    let mut functions = first.functions.clone();
    for (function, slot) in functions.iter_mut().enumerate() {
        let function = function as u32;
        let (Some(kinds), Some(columns)) = (slot, columns(program, first, bodies, function)?)
        else {
            continue;
        };
        let width = columns.states.iter().flatten().count();
        kinds.states = kinds.states.map(width, |state| {
            state
                .iter()
                .zip(&columns.states)
                .filter(|(_, column)| column.is_some())
                .map(|(value, _)| *value)
                .collect()
        });
        for relations in &mut kinds.relations {
            *relations = relations.renamed(&columns.rows)?;
        }
    }
    boxes_alike(&first.facts, bodies, &functions).then_some(functions)
}

/// How the columns of `function`'s states in `first` become those of `bodies`, each its index there: in the states, every
/// column but the home of a capture the code no longer accesses; in the relations, also none for the home of a folded
/// capture the code still stores, which no read reads. `Some(None)` where nothing folds; `None` where a read of a
/// folded capture stays.
fn columns(
    program: &ResidualProgram,
    first: &Analysis,
    bodies: &Bodies,
    function: u32,
) -> Option<Option<Columns>> {
    let folded = folded(first, bodies, function)?;
    if folded.is_empty() {
        return Some(None);
    }
    let (old, new) = (first.bodies.captures(function), bodies.captures(function));
    let homes = first.bodies.registers(function)
        + usize::from(program.function(first.bodies.origin(function)).locals);
    let width = first.functions[function as usize]
        .as_ref()
        .map(|kinds| kinds.states.width())
        .filter(|width| *width > 0)
        .unwrap_or(homes + old.len());
    let home = |at: usize| at.checked_sub(homes).and_then(|capture| old.get(capture));
    let states =
        renaming((0..width).map(|at| home(at).is_none_or(|capture| new.contains(capture))));
    let rows = (0..width)
        .zip(&states)
        .map(|(at, column)| {
            column.filter(|_| home(at).is_none_or(|capture| !folded.contains(capture)))
        })
        .collect();
    Some(Some(Columns { states, rows }))
}

/// The captures whose reads `function` folds, as (depth, slot); `None` where a read of one stays.
fn folded(first: &Analysis, bodies: &Bodies, function: u32) -> Option<Vec<(u16, u16)>> {
    let code = bodies.code(function);
    let folded: Vec<(u16, u16)> = first
        .bodies
        .code(function)
        .iter()
        .zip(code)
        .filter(|(was, is)| was.words() != is.words())
        .map(|(was, _)| capture(*was))
        .collect();
    let read = |instruction: &&WideInstruction| instruction.op().traits().has(Traits::CAPTURE_LOAD);
    let stays = code
        .iter()
        .filter(read)
        .any(|read| folded.contains(&capture(*read)));
    (!stays).then_some(folded)
}

/// The capture an access names: (depth, slot).
fn capture(instruction: WideInstruction) -> (u16, u16) {
    (instruction.capture_depth(), instruction.capture_slot())
}

/// Whether the reached capture accesses of `functions` (with `bodies`' code) box the environments `facts` holds boxed
/// (`Facts::boxed`): every one on a store's way, and on a read's where it boxes (`heap::read_boxes`).
fn boxes_alike(facts: &Facts, bodies: &Bodies, functions: &[Option<FunctionKinds>]) -> bool {
    let mut rebuilt = facts.clone();
    rebuilt.boxed = BitSet::new(rebuilt.boxed.len());
    for (function, kinds) in functions.iter().enumerate() {
        let Some(kinds) = kinds else {
            continue;
        };
        let code = bodies.code(function as u32);
        for (_, instruction) in code
            .iter()
            .enumerate()
            .filter(|(pc, _)| kinds.states.reached(*pc))
        {
            let traits = instruction.op().traits();
            let stores = traits.has(Traits::CAPTURE_STORE);
            if !stores && !traits.has(Traits::CAPTURE_LOAD) {
                continue;
            }
            let scopes = heap::scopes(facts, function as u32, instruction.capture_depth());
            let Some(frame) = scopes.last() else {
                continue;
            };
            if stores || heap::read_boxes(&heap::captured(facts, *frame, *instruction)) {
                rebuilt.box_scopes(&scopes);
            }
        }
    }
    rebuilt.boxed == facts.boxed
}

/// The columns a projection keeps (`columns`): of the states, and of the relations' registers.
struct Columns {
    states: Vec<Option<u16>>,
    rows: Vec<Option<u16>>,
}

/// Each column's index among the columns `kept` keeps, in order; `None` for one it drops.
fn renaming(kept: impl Iterator<Item = bool>) -> Vec<Option<u16>> {
    let mut next = 0u16;
    kept.map(|kept| {
        kept.then(|| {
            next += 1;
            next - 1
        })
    })
    .collect()
}
