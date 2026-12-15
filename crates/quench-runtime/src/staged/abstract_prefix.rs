//! A constructor's must-store prefix: the atoms it stores on `this` on every path before `this` can be observed. A
//! construction's fresh record is reached by no other code until the constructor exposes or returns `this`, or
//! runs anything that may reach it, so at that point every atom stored on all paths to it is its own. A path that
//! raises makes no record and counts for nothing.
use super::program_set::ProgramSet;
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

/// The atoms function `index` stores on `this` on every path before `this` can be observed, as global atoms: its
/// own file's rows decode it (`ProgramSet::context`, `ProgramSet::instructions`).
#[cold]
pub(super) fn receiver_prefix(program: &ResidualProgram, index: usize, context: DecodeContext<'_>) -> Vec<Atom> {
    let function = program.function(index);
    // Exceptional edges can bypass stores along the ordinary successors.
    if !set.record(index).handlers.is_empty() {
        return Vec::new();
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
