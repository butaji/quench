//! Arrow chains that read implicit bindings and `this` fields.

use super::*;

/// How many arrows deep `arrow_chain_reads_implicit_bindings` follows a `MakeClosure` chain
/// before it answers that the chain reads implicit bindings.
pub(super) const ARROW_CHAIN_DEPTH: u8 = 8;

/// Whether function `id` of `code`, an arrow, or an arrow it makes through arrows alone,
/// reads an implicit binding of the activation it would resolve in: `this`, `arguments`,
/// `new.target`, a home object or any by-name binding (bounded at eight levels, past which
/// it answers `true`). A non-arrow binds its own.
pub fn arrow_chain_reads_implicit_bindings(code: &ResidualProgram, id: u32) -> bool {
    arrow_reads(code, id, ARROW_CHAIN_DEPTH, true)
}

/// `arrow_chain_reads_implicit_bindings` beside `this`: what an environment window that binds
/// `this` alone (`window_environment`) leaves unanswered, as `new.target` or `arguments`.
pub fn arrow_chain_reads_bindings_beside_this(code: &ResidualProgram, id: u32) -> bool {
    arrow_reads(code, id, ARROW_CHAIN_DEPTH, false)
}

/// Whether arrow `id` of `code`, `depth` levels from the chain's bound, reads a binding of its
/// maker's activation, counting reads of `this` where `this_reads`.
fn arrow_reads(code: &ResidualProgram, id: u32, depth: u8, this_reads: bool) -> bool {
    let Some(depth) = depth.checked_sub(1) else {
        return true;
    };
    let Some(function) = code.function_get(id as usize) else {
        return true;
    };
    function.kind.is_arrow()
        && function
            .instructions()
            .any(|instruction| instruction_reads(code, instruction, depth, this_reads))
}

/// Whether one instruction of an arrow reads a binding of its maker's activation.
fn instruction_reads(
    code: &ResidualProgram,
    instruction: WideInstruction,
    depth: u8,
    this_reads: bool,
) -> bool {
    let op = instruction.op();
    op.immediate_role() == ImmediateRole::SuperinstructionIndex
        || op.reads_arguments()
        || match op {
            Op::InitializeThis
            | Op::SuperCallCheck
            | Op::LoadCallee
            | Op::LoadName
            | Op::LoadNameCall
            | Op::LoadNameTypeof
            | Op::ResolveName
            | Op::LoadResolvedName
            | Op::DeleteName
            | Op::StoreName
            | Op::StoreResolvedName
            | Op::StoreResolvedNameStrict
            | Op::StoreVarBinding
            | Op::LoadGlobalLexical
            | Op::StoreGlobalLexical => true,
            Op::MakeClosure => arrow_reads(
                code,
                instruction.closure_function_index(),
                depth,
                this_reads,
            ),
            _ => this_reads && reads_receiver(code, instruction),
        }
}

/// Direct activations and lexical arrows need the same receiver. Stores and
/// method calls can carry it in the row itself, with no load or field operand.
pub(super) fn reads_receiver(code: &ResidualProgram, instruction: WideInstruction) -> bool {
    let op = instruction.op();
    if op.traits().has(Traits::THIS_RECEIVER) || crate::staged::loads_this(op) {
        return true;
    }
    // A field-like encoding in a non-operand can only retain an extra binding.
    let site_base_is_this = |index: usize| {
        code.field_sites
            .get(index)
            .is_some_and(|site| site.base == FieldBase::THIS)
    };
    let lookup_reads_this = op.immediate_role() == ImmediateRole::FieldLookup
        && match instruction.field_lookup() {
            Some(FieldLookup::Atom { base, .. }) => base == FieldBase::THIS,
            Some(FieldLookup::Site(index)) => site_base_is_this(index),
            None => false,
        };
    lookup_reads_this
        || [instruction.a(), instruction.b(), instruction.c()]
            .into_iter()
            .any(|value| {
                Operand(value)
                    .field_index()
                    .is_some_and(|index| site_base_is_this(usize::from(index)))
            })
}
