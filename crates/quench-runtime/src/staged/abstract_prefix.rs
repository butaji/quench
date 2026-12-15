//! A constructor's must-store prefix: the atoms it stores on `this` on every path before `this` can be observed. A
//! construction's fresh record is reached by no other code until the constructor exposes or returns `this`, or
//! runs anything that may reach it, so at that point every atom stored on all paths to it is its own. A path that
//! raises makes no record and counts for nothing.
use super::program_set::ProgramSet;
use super::{DecodeContext, Operation};
use crate::bytecode::{
    FieldBase, FieldLookup, Op, ResidualProgram, WideInstruction, arrow_chain_reads_implicit_bindings, for_each_instruction_successor,
};

/// What an instruction does to the prefix.
enum Effect {
    /// Stores `atom` on `this`.
    Store(u32),
    /// A read through this can only continue through a field already established as own.
    Read(u32),
    /// Moves registers, locals or constants, computes a Number or branches: `this` stays unobserved.
    Quiet,
    /// Where `this` may be observed (a return, an escape or an unknown operation): the prefix ends here.
    Observes,
}

impl Effect {
    fn field_read(base: FieldBase, atom: u32) -> Self {
        if base == FieldBase::THIS { Self::Read(atom) } else { Self::Quiet }
    }

    fn observes(&self, own: &[u32]) -> bool {
        match self {
            Self::Read(atom) => !own.contains(atom),
            Self::Observes => true,
            _ => false,
        }
    }
}

// Before any escape a call through registers cannot reach the fresh receiver.
// Direct eval and arrows with implicit captures can, even without a LoadThis.
fn detached(program: &ResidualProgram, instruction: WideInstruction) -> bool {
    match instruction.op() {
        Op::MakeClosure => !arrow_chain_reads_implicit_bindings(program, instruction.closure_function_index()),
        Op::Call => !instruction.resolves_dynamic_scope(),
        Op::Construct | Op::SetIndex | Op::LoadName => true,
        _ => false,
    }
}

fn effect(program: &ResidualProgram, instruction: WideInstruction, context: DecodeContext<'_>) -> Effect {
    if instruction.split_return().1 {
        return Effect::Observes;
    }
    match Operation::<(), ()>::decode(instruction, context) {
        Some(Operation::GetField {
            lookup: FieldLookup::Atom { base, atom, .. },
            ..
        }) => {
            Effect::field_read(base, atom)
        }
        Some(Operation::SetField { base: None, atom, .. }) => Effect::Store(atom),
        Some(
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
            | Operation::TypeofTest { .. },
        ) => Effect::Quiet,
        _ if detached(program, instruction) => Effect::Quiet,
        _ => Effect::Observes,
    }
}

/// The atoms function `index` stores on `this` on every path before `this` can be observed, as global atoms: its
/// own file's rows decode it (`ProgramSet::context`, `ProgramSet::instructions`).
#[cold]
pub(super) fn receiver_prefix(set: &ProgramSet<'_>, index: u32) -> Vec<u32> {
    let (program, _) = set.function(index);
    // Exceptional edges can bypass stores along the ordinary successors.
    if !set.record(index).handlers.is_empty() {
        return Vec::new();
    }
    let context = set.context(index);
    let code: Vec<WideInstruction> = set.instructions(index);
    let effects: Vec<Effect> = code.iter().map(|&instruction| effect(program, instruction, context)).collect();
    let stored = must_store(&code, &effects);
    let mut observed = effects.iter().zip(&stored).filter_map(|(effect, entry)| {
        let own = entry.as_ref()?;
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

/// Meet an incoming edge in place. Revisit the consumer only when a fact is lost.
#[cold]
fn merge(into: &mut Option<Vec<u32>>, after: &[u32]) -> bool {
    let Some(old) = into else {
        *into = Some(after.to_vec());
        return true;
    };
    let before = old.len();
    old.retain(|atom| after.contains(atom));
    old.len() != before
}

#[cold]
fn must_store(code: &[WideInstruction], effects: &[Effect]) -> Vec<Option<Vec<u32>>> {
    // Forward, a must-analysis: the atoms stored on every path into each pc (`None` before any path reaches it).
    let mut stored: Vec<Option<Vec<u32>>> = vec![None; code.len()];
    let mut work: Vec<usize> = Vec::new();
    if !code.is_empty() {
        stored[0] = Some(Vec::new());
        work.push(0);
    }
    let mut after = Vec::new();
    while let Some(pc) = work.pop() {
        let Some(entry) = &stored[pc] else { continue };
        after.clone_from(entry);
        match effects[pc] {
            ref effect if effect.observes(&after) => continue,
            Effect::Store(atom) if !after.contains(&atom) => after.push(atom),
            _ => {}
        }
        for_each_instruction_successor(pc, code[pc], |successor| {
            let Some(into) = stored.get_mut(successor) else {
                return;
            };
            if merge(into, &after) {
                work.push(successor);
            }
        });
    }
    stored
}
