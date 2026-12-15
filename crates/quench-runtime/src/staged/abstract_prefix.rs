//! A constructor's must-store prefix: the atoms it stores on `this` on every path before `this` can be observed. A
//! construction's fresh record is reached by no other code until the constructor exposes or returns `this`, or
//! runs anything that may reach it, so at that point every atom stored on all paths to it is its own. A path that
//! raises makes no record and counts for nothing.
use super::program_set::ProgramSet;
use super::{DecodeContext, Operation};
use crate::bytecode::{
    Analysis, Atom, FieldBase, FieldLookup, Forward, Op, ResidualProgram, Successors,
    WideInstruction, arrow_chain_reads_implicit_bindings, fold_cfg,
};
use quench_rows::Lattice;

/// What an instruction does to the prefix.
enum Effect {
    /// Stores `atom` on `this`.
    Store(Atom),
    /// A read through this can only continue through a field already established as own.
    Read(Atom),
    /// Moves registers, locals or constants, computes a Number or branches: `this` stays unobserved.
    Quiet,
    /// Where `this` may be observed (a return, an escape or an unknown operation): the prefix ends here.
    Observes,
}

impl Effect {
    fn field_read(base: FieldBase, atom: Atom) -> Self {
        if base == FieldBase::THIS {
            Self::Read(atom)
        } else {
            Self::Quiet
        }
    }
}

// Before any escape a call through registers cannot reach the fresh receiver.
// Direct eval and arrows with implicit captures can, even without a LoadThis.
fn detached(program: &ResidualProgram, instruction: WideInstruction) -> bool {
    match instruction.op() {
        Op::MakeClosure => {
            !arrow_chain_reads_implicit_bindings(program, instruction.closure_function_index())
        }
        Op::Call => !instruction.resolves_dynamic_scope(),
        Op::Construct | Op::SetIndex | Op::LoadName => true,
        _ => false,
    }
}

fn effect(
    program: &ResidualProgram,
    instruction: WideInstruction,
    context: DecodeContext<'_>,
) -> Effect {
    if instruction.split_return().1 {
        return Effect::Observes;
    }
    let Some(op) = Operation::<(), ()>::decode(instruction, context) else {
        return undecoded_effect(program, instruction);
    };
    match op {
        Operation::GetField {
            lookup: FieldLookup::Atom { base, atom, .. },
            ..
        } => Effect::field_read(base, atom),
        Operation::SetField {
            base: None, atom, ..
        } => Effect::Store(atom),
        Operation::Move { .. }
        | Operation::LoadConst { .. }
        | Operation::LoadLocalPlain { .. }
        | Operation::StoreLocalPlain { .. }
        | Operation::InitializeLocal { .. }
        | Operation::LoadCallee { .. }
        | Operation::LoadCapture { .. }
        | Operation::LoadEnvLocal { .. }
        | Operation::Number(_)
        | Operation::Jump
        | Operation::JumpIf { .. }
        | Operation::CompareJump { .. }
        | Operation::TypeofTest { .. } => Effect::Quiet,
        _ => undecoded_effect(program, instruction),
    }
}

/// The effect of an instruction that decodes to no operation the effect names: quiet where it is detached.
fn undecoded_effect(program: &ResidualProgram, instruction: WideInstruction) -> Effect {
    if detached(program, instruction) {
        Effect::Quiet
    } else {
        Effect::Observes
    }
}

/// The atoms function `index` stores on `this` on every path before `this` can be observed, as global atoms: its
/// own file's rows decode it (`ProgramSet::context`, `ProgramSet::instructions`).
#[cold]
pub(super) fn receiver_prefix(set: &ProgramSet<'_>, index: u32) -> Vec<Atom> {
    let function = set.record(index);
    // Exceptional edges can bypass stores along the ordinary successors.
    if !function.handlers.is_empty() {
        return Vec::new();
    }
    let (program, _) = set.function(index);
    let context = set.context(index);
    let code = set.instructions(index);
    let effects: Vec<_> = code
        .iter()
        .map(|&op| effect(program, op, context))
        .collect();
    let successors = Successors::of(function, &code);
    let stored =
        fold_cfg::<Prefix, Forward, _, _>(&successors, &mut MustStore { effects: &effects });
    let mut observed = effects.iter().zip(&stored).filter_map(|(effect, entry)| {
        let Prefix::Building(own) = entry else {
            return None;
        };
        effect.observes(own).then_some(own)
    });
    let Some(first) = observed.next() else {
        return Vec::new();
    };
    let mut atoms = first.clone();
    for at in observed {
        atoms.retain(|atom| at.contains(atom));
    }
    atoms
}

/// Reachability belongs to the solver. A reached path either still builds the
/// receiver or already contributed its prefix at its first observation.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Prefix {
    Building(Vec<Atom>),
    Observed,
}

impl Effect {
    fn observes(&self, own: &[Atom]) -> bool {
        match self {
            Self::Read(atom) => !own.contains(atom),
            Self::Observes => true,
            Self::Quiet | Self::Store(_) => false,
        }
    }
}

impl Prefix {
    fn advance(&self, effect: &Effect) -> Self {
        let Self::Building(own) = self else {
            return Self::Observed;
        };
        if effect.observes(own) {
            return Self::Observed;
        }
        let mut after = own.clone();
        if let Effect::Store(atom) = effect
            && !own.contains(atom)
        {
            after.push(*atom);
        }
        Self::Building(after)
    }
}

/// The must-store lattice ordered by reverse inclusion of the atoms a path holds: a path that observes holds nothing
/// more, so it is the bottom, and no path yet holds nothing, the top.
impl Lattice for Prefix {
    /// The fact nothing is guaranteed by: the atoms of no path.
    const TOP: Self = Self::Building(Vec::new());
    /// The fact of a path that observes, or that no path reaches: it constrains no join.
    const BOTTOM: Self = Self::Observed;

    /// The atoms both paths store; an observed path contributes nothing.
    fn join(self, other: Self) -> Self {
        match (self, other) {
            (Self::Building(a), Self::Building(b)) => {
                Self::Building(a.into_iter().filter(|atom| b.contains(atom)).collect())
            }
            (Self::Observed, live) | (live, Self::Observed) => live,
        }
    }

    /// The atoms either path stores; an observed path absorbs it.
    fn meet(self, other: Self) -> Self {
        match (self, other) {
            (Self::Building(mut a), Self::Building(b)) => {
                for atom in b {
                    if !a.contains(&atom) {
                        a.push(atom);
                    }
                }
                Self::Building(a)
            }
            (Self::Observed, _) | (_, Self::Observed) => Self::Observed,
        }
    }
}

/// The must-store problem: each instruction advances the prefix by its effect, and the entry holds nothing.
struct MustStore<'a> {
    effects: &'a [Effect],
}

impl Analysis<Prefix> for MustStore<'_> {
    fn transfer(&mut self, pc: usize, state: &Prefix) -> Prefix {
        match self.effects.get(pc) {
            Some(effect) => state.advance(effect),
            None => state.clone(),
        }
    }

    fn seed(&self, pc: usize) -> Prefix {
        if pc == 0 {
            Prefix::Building(Vec::new())
        } else {
            Prefix::BOTTOM
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const X: Atom = Atom::from_raw(0);
    const Y: Atom = Atom::from_raw(1);

    #[test]
    fn a_read_can_continue_only_after_all_incoming_paths_store_the_field() {
        let start = Prefix::Building(Vec::new());
        let left = start.advance(&Effect::Store(X)).advance(&Effect::Store(Y));
        let right = start.advance(&Effect::Store(Y));
        let both = left.join(right.clone());
        assert_eq!(both.advance(&Effect::Read(X)), Prefix::Observed);
        assert_eq!(both.advance(&Effect::Read(Y)), right);
        assert_eq!(both.advance(&Effect::Store(Y)), right);
    }

    #[test]
    fn no_store_after_observation_adds_a_guarantee() {
        let building = Prefix::Building(vec![X]);
        let observed = building.advance(&Effect::Observes);
        assert_eq!(observed.advance(&Effect::Store(Y)), Prefix::Observed);
        assert_eq!(observed.clone().join(building.clone()), building);
        assert_eq!(building.clone().join(observed), building);
        assert_eq!(building.advance(&Effect::Quiet), building);
    }
}
