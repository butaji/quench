//! A constructor's must-store prefix: the atoms it stores on `this` on every path before `this` can be observed. A
//! construction's fresh record is reached by no other code until the constructor reads, passes or returns `this`, or
//! runs anything that may reach it, so at that point every atom stored on all paths to it is its own. A path that
//! raises makes no record and counts for nothing.
use super::program_set::ProgramSet;
use super::{DecodeContext, Operation};
use crate::bytecode::{WideInstruction, for_each_instruction_successor};

/// What an instruction does to the prefix.
enum Effect {
    /// Stores `atom` on `this`.
    Store(u32),
    /// Moves registers, locals or constants, computes a Number or branches: `this` stays unobserved.
    Quiet,
    /// Where `this` may be observed (a return, a call, a read of a field, anything else): the prefix ends here.
    Observes,
}

fn effect(instruction: WideInstruction, context: DecodeContext<'_>) -> Effect {
    if instruction.split_return().1 {
        return Effect::Observes;
    }
    match Operation::<(), ()>::decode(instruction, context) {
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
        _ => Effect::Observes,
    }
}

/// The atoms function `index` stores on `this` on every path before `this` can be observed, as global atoms: its
/// own file's rows decode it (`ProgramSet::context`, `ProgramSet::instructions`).
#[cold]
pub(super) fn receiver_prefix(set: &ProgramSet<'_>, index: u32) -> Vec<u32> {
    let context = set.context(index);
    let code: Vec<WideInstruction> = set.instructions(index);
    let effects: Vec<Effect> = code.iter().map(|&instruction| effect(instruction, context)).collect();
    // Forward, a must-analysis: the atoms stored on every path into each pc (`None` before any path reaches it).
    let mut stored: Vec<Option<Vec<u32>>> = vec![None; code.len()];
    let mut work: Vec<usize> = Vec::new();
    if !code.is_empty() {
        stored[0] = Some(Vec::new());
        work.push(0);
    }
    while let Some(pc) = work.pop() {
        let Some(mut after) = stored[pc].clone() else { continue };
        match effects[pc] {
            Effect::Observes => continue,
            Effect::Store(atom) if !after.contains(&atom) => after.push(atom),
            _ => {}
        }
        for_each_instruction_successor(pc, code[pc], |successor| {
            let Some(into) = stored.get_mut(successor) else { return };
            let joined = match into {
                Some(old) => old.iter().copied().filter(|atom| after.contains(atom)).collect(),
                None => after.clone(),
            };
            if into.as_ref() != Some(&joined) {
                *into = Some(joined);
                work.push(successor);
            }
        });
    }
    let mut observed = (0..code.len()).filter(|&pc| matches!(effects[pc], Effect::Observes)).filter_map(|pc| stored[pc].as_ref());
    let Some(first) = observed.next() else { return Vec::new() };
    let mut atoms = first.clone();
    for at in observed {
        atoms.retain(|atom| at.contains(atom));
    }
    atoms
}
