//! A constructor's must-store prefix: the atoms it stores on `this` on every path before `this` can be observed. A
//! construction's fresh record is reached by no other code until the constructor exposes or returns `this`, or
//! runs anything that may reach it, so at that point every atom stored on all paths to it is its own. A path that
//! raises makes no record and counts for nothing.
use super::{DecodeContext, Operation};
use crate::bytecode::{
    Atom, Dataflow, FieldBase, Successors, FieldLookup, Op, ResidualProgram, WideInstruction, arrow_chain_reads_implicit_bindings, solve,
};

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
        if base == FieldBase::THIS { Self::Read(atom) } else { Self::Quiet }
    }

    /// Whether this effect observes `this` while the atoms `own` are stored on it: an escape always
    /// does, and a read does unless it reads a field already established as own.
    fn observes(&self, own: &[Atom]) -> bool {
        match self {
            Self::Observes => true,
            Self::Read(atom) => !own.contains(atom),
            Self::Store(_) | Self::Quiet => false,
        }
    }
}

// Before any escape a call through registers cannot reach the fresh receiver.
// Direct eval and arrows with implicit captures can, even without a LoadThis.
fn detached(program: &ResidualProgram, instruction: WideInstruction) -> bool {
    match instruction.op() {
        Op::MakeClosure => !arrow_chain_reads_implicit_bindings(program, instruction.closure_function_index()),
        Op::Call => !instruction.resolves_dynamic_scope(),
        Op::Construct | Op::SetIndex | Op::SetIndexStrict | Op::LoadName => true,
        _ => false,
    }
}

fn effect(program: &ResidualProgram, instruction: WideInstruction, context: DecodeContext<'_>) -> Effect {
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
        Operation::SetField { base: None, atom, .. } => Effect::Store(atom),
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

/// The atoms function `index` stores on `this` on every path before `this` can be observed.
#[cold]
pub(super) fn receiver_prefix(program: &ResidualProgram, index: usize, context: DecodeContext<'_>) -> Vec<Atom> {
    let function = program.function(index);
    // Exceptional edges can bypass stores along the ordinary successors.
    if !function.handlers.is_empty() {
        return Vec::new();
    }
    let code: Vec<WideInstruction> = function.instructions().collect();
    let effects: Vec<Effect> = code.iter().map(|&instruction| effect(program, instruction, context)).collect();
    let successors = Successors::of(function, &code);
    let stored = solve(&code, &successors, MustStore { effects: &effects });
    let mut observed = effects.iter().zip(&stored).filter_map(|(effect, entry)| {
        let own = entry.as_ref()?.as_ref()?;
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

/// The atoms stored on `this` on every path into each pc, as a must-analysis. `None` where no
/// store fact flows: a path that observed `this` ends there, so its successors get nothing from it.
struct MustStore<'a> {
    effects: &'a [Effect],
}

impl Dataflow for MustStore<'_> {
    type Fact = Option<Vec<Atom>>;

    fn entry(&self) -> Self::Fact {
        Some(Vec::new())
    }

    fn transfer(&mut self, pc: usize, _instruction: &WideInstruction, before: &Self::Fact) -> Self::Fact {
        let after = before.as_ref()?;
        match &self.effects[pc] {
            effect if effect.observes(after) => None,
            Effect::Store(atom) if !after.contains(atom) => {
                let mut stored = after.clone();
                stored.push(*atom);
                Some(stored)
            }
            _ => before.clone(),
        }
    }

    fn join(&self, a: &Self::Fact, b: &Self::Fact) -> Self::Fact {
        match (a, b) {
            (Some(a), Some(b)) => Some(a.iter().copied().filter(|atom| b.contains(atom)).collect()),
            (Some(only), None) | (None, Some(only)) => Some(only.clone()),
            (None, None) => None,
        }
    }
}
