//! Whole-program facts a frozen image folds: the globals and prototype fields the program
//! writes exactly once, with an immediate, before anything can observe them. Atoms are dense
//! ids, so each table is a flat vector indexed by atom.

use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::bitset::BitSet;

type FrozenValues = quench_runtime::dense_map::DenseMap<Value>;

/// How many instructions of the program, over all functions, `counted` gives each atom.
fn atom_store_counts(
    program: &ResidualProgram,
    counted: impl Fn(WideInstruction) -> bool,
) -> Vec<u32> {
    let mut counts = vec![0_u32; program.atoms.len()];
    for id in 0..program.function_count() {
        let function = program.function(id);
        for &packed in function.code.iter() {
            let instruction = function.widened(packed);
            if counted(instruction)
                && let Some(count) = counts.get_mut(instruction.atom_index() as usize)
            {
                *count += 1;
            }
        }
    }
    counts
}

/// The root's stores `stored` names an atom for, whose source register holds an immediate
/// the root loaded, as (atom, value) in program order.
fn root_immediate_stores(
    program: &ResidualProgram,
    stored: impl Fn(WideInstruction) -> Option<Atom>,
) -> FrozenValues {
    let root = program.function(0);
    let mut values = FrozenValues::default();
    let mut immediates: Vec<Option<Value>> = vec![None; usize::from(root.registers)];
    for &packed in root.code.iter() {
        let instruction = root.widened(packed);
        for register in instruction.written_registers() {
            if let Some(slot) = immediates.get_mut(usize::from(register)) {
                *slot = None;
            }
        }
        if let Some((destination, constant)) =
            quench_runtime::staged::Operation::<(), ()>::decode_constant_load(instruction)
        {
            let value = program.constants.get(constant).and_then(facts::immediate);
            if let Some(slot) = immediates.get_mut(usize::from(destination)) {
                *slot = value;
            }
        } else if let Some(atom) = stored(instruction)
            && let Some(Some(value)) = immediates.get(usize::from(instruction.register_a()))
        {
            values.insert(atom, *value);
        }
    }
    values
}

/// Whole-program globals a frozen image may fold: a `var` the program writes exactly
/// once, with an immediate, before any other function can observe it.
pub(crate) fn frozen_globals(program: &ResidualProgram) -> FrozenValues {
    let mut candidates = BitSet::default();
    program
        .function(0)
        .global_var_atoms()
        .iter()
        .for_each(|&atom| {
            candidates.insert_growing(atom as usize);
        });
    let stores = atom_store_counts(program, |instruction| instruction.op().stores_name());
    // The declaration's own store (`initializing`) carries its initializer.
    root_immediate_stores(program, |instruction| {
        // `atom_index` is a by-name op's field: read it only where the op stores a name.
        if !instruction.op().stores_name() {
            return None;
        }
        let atom = instruction.atom_index();
        (instruction.b() != 0
            && candidates.contains(atom as usize)
            && stores.get(atom as usize) == Some(&1))
        .then_some(atom)
    })
}

/// Whole-program prototype values: a field the root stores exactly once with an
/// immediate (a constructor's `prototype.k = <immediate>`), folded at each read and
/// guarded there. Accessor definitions are outside this analysis.
// HAND-WRITTEN [Operation SetField]
// Why: matches SetField and SetFieldStrict by hand to find stores to a register receiver that freeze a field.
// Delete by: a store query on the staged SetField row (staged/property_write.rs) answers the receiver test, replacing this match.
pub(crate) fn frozen_fields(program: &ResidualProgram) -> FrozenValues {
    // A store to a register receiver (`SetField`, `SetFieldStrict`); a store to `this` is not one.
    let field_store = |instruction: WideInstruction| {
        matches!(
            crate::compiled::decoded(instruction),
            Some(quench_runtime::staged::Operation::SetField { base: Some(_), .. })
        )
    };
    let counts = atom_store_counts(program, field_store);
    root_immediate_stores(program, |instruction| {
        if !field_store(instruction) {
            return None;
        }
        let atom = instruction.atom_index();
        (counts.get(atom as usize) == Some(&1)).then_some(atom)
    })
}





/// The whole-program values a closed image's lane bodies fold, each checked at its read site
/// (`Division`-independent: a frozen value's binding time is Static, `staged::division`):
/// derived once per image, read by every function's lowering.
pub(crate) struct ClosedFrozen {
    /// The globals the program writes once with an immediate (`frozen_globals`).
    pub(crate) globals: FrozenValues,
    /// The prototype fields the program writes once with an immediate (`frozen_fields`).
    pub(crate) fields: FrozenValues,
}

impl ClosedFrozen {
    pub(crate) fn of(program: &ResidualProgram) -> Self {
        Self {
            globals: frozen_globals(program),
            fields: frozen_fields(program),
        }
    }
}
