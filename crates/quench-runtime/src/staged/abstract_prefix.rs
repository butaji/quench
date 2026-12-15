//! A constructor's must-store prefix: the atoms it stores on `this` on every path before `this` can be observed. A
//! construction's fresh record is reached by no other code until the constructor reads, passes or returns `this`, or
//! runs anything that may reach it, so at that point every atom stored on all paths to it is its own. A path that
//! raises makes no record and counts for nothing.
use super::{DecodeContext, Operation};
use crate::bytecode::{ResidualProgram, WideInstruction, for_each_instruction_successor};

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
        None |
        Some(Operation::LoadLocalChecked { .. }) |
        Some(Operation::StoreLocalChecked { .. }) |
        Some(Operation::LoadThis { .. }) |
        Some(Operation::RequireObjectCoercible { .. }) |
        Some(Operation::RequireIteratorResult { .. }) |
        Some(Operation::LogicalNot { .. }) |
        Some(Operation::TypeofIndex { .. }) |
        Some(Operation::TypeofString { .. }) |
        Some(Operation::IndexWrite { .. }) |
        Some(Operation::AddSite { .. }) |
        Some(Operation::NamingSite { .. }) |
        Some(Operation::InstanceOf { .. }) |
        Some(Operation::DirectArray { .. }) |
        Some(Operation::ArrayLength { .. }) |
        Some(Operation::TypedLength { .. }) |
        Some(Operation::ArrayAppend { .. }) |
        Some(Operation::Allocate { .. }) |
        Some(Operation::SuperConstArrayObject2 { .. }) |
        Some(Operation::DefineElement { .. }) |
        Some(Operation::Safepoint { .. }) |
        Some(Operation::GuardIdentity { .. }) |
        Some(Operation::GuardRealm { .. }) |
        Some(Operation::GuardDeclared { .. }) |
        Some(Operation::GuardPrototype { .. }) |
        Some(Operation::GuardShape { .. }) |
        Some(Operation::GuardStores { .. }) |
        Some(Operation::BackEdge { .. }) |
        Some(Operation::IndexSetHelper { .. }) |
        Some(Operation::LoadName { .. }) |
        Some(Operation::Void { .. }) |
        Some(Operation::Unary { .. }) |
        Some(Operation::PropertyKey { .. }) |
        Some(Operation::Equality { .. }) |
        Some(Operation::Binary { .. }) |
        Some(Operation::StoreEnvLocal { .. }) |
        Some(Operation::ArgumentsLength { .. }) |
        Some(Operation::ArgumentGet { .. }) |
        Some(Operation::CloneEnv { .. }) |
        Some(Operation::GlobalTypeof { .. }) |
        Some(Operation::SetFunctionName { .. }) |
        Some(Operation::GlobalWrite { .. }) |
        Some(Operation::GlobalLexicalLoad { .. }) |
        Some(Operation::GlobalLexicalStore { .. }) |
        Some(Operation::Protocol { .. }) |
        Some(Operation::ForInNext { .. }) |
        Some(Operation::EnumeratedGet { .. }) |
        Some(Operation::FieldStoreMiss { .. }) |
        Some(Operation::IteratorCleanupPush { .. }) |
        Some(Operation::IteratorCleanupPop { .. }) |
        Some(Operation::StringCaseIndex { .. }) |
        Some(Operation::Suspend { .. }) |
        Some(Operation::Nop { .. }) |
        Some(Operation::GetField { .. }) |
        Some(Operation::SetField { .. }) |
        Some(Operation::StoreField { .. }) |
        Some(Operation::FieldGetHost { .. }) |
        Some(Operation::FieldAdd { .. }) |
        Some(Operation::Delete { .. }) |
        Some(Operation::IndexGetHost { .. }) |
        Some(Operation::Call { .. }) |
        Some(Operation::SpreadCall { .. }) |
        Some(Operation::SuperCall { .. }) |
        Some(Operation::Return { .. }) |
        Some(Operation::Throw { .. }) |
        Some(Operation::ElementRead { .. }) |
        Some(Operation::ElementReadOperand { .. }) |
        Some(Operation::IncDecLocal { .. }) |
        Some(Operation::ElementWrite { .. }) |
        Some(Operation::StoreCapture { .. }) |
        Some(Operation::WasmFloat { .. }) |
        Some(Operation::WasmInt { .. }) |
        Some(Operation::WasmJump { .. }) |
        Some(Operation::BranchTable { .. }) |
        Some(Operation::WasmState { .. }) |
        Some(Operation::WasmAccess { .. }) |
        Some(Operation::WasmVector { .. }) |
        Some(Operation::Prologue { .. }) |
        Some(Operation::BodyEntry { .. }) => Effect::Observes,
    }
}

/// The atoms function `index` stores on `this` on every path before `this` can be observed.
#[cold]
pub(super) fn receiver_prefix(program: &ResidualProgram, index: usize, context: DecodeContext<'_>) -> Vec<u32> {
    let code: Vec<WideInstruction> = program.function(index).instructions().collect();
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
            Effect::Quiet { .. } => {}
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
