//! Arrow chains that read implicit bindings and `this` fields.

#[allow(unused_imports)]
use super::*;

/// Whether function `id` of `code`, an arrow, or an arrow it makes through arrows alone,
/// reads an implicit binding of the activation it would resolve in: `this`, `arguments`,
/// `new.target`, a home object or any by-name binding (bounded at eight levels, past which
/// it answers `true`). A non-arrow binds its own.
/// How many arrows deep `arrow_chain_reads_implicit_bindings` follows a `MakeClosure` chain
/// before it answers that the chain reads implicit bindings.
pub(super) const ARROW_CHAIN_DEPTH: u8 = 8;

pub fn arrow_chain_reads_implicit_bindings(code: &ResidualProgram, id: u32) -> bool {
    fn reads(code: &ResidualProgram, id: u32, depth: u8) -> bool {
        let Some(depth) = depth.checked_sub(1) else {
            return true;
        };
        let Some(function) = code.function_get(id as usize) else {
            return true;
        };
        if !function.is_arrow {
            return false;
        }
        function.instructions().any(|instruction| {
            let op = instruction.op();
            op.immediate_role() == ImmediateRole::SuperinstructionIndex
                || op.reads_arguments()
                || match op {
                    Op::LoadThis
                    | Op::InitializeThis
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
                    | Op::StoreVarBinding
                    | Op::LoadGlobalLexical
                    | Op::StoreGlobalLexical => true,
                    Op::MakeClosure => reads(code, instruction.closure_function_index(), depth),
                    _ => reads_this_field(code, instruction),
                }
        })
    }
    reads(code, id, ARROW_CHAIN_DEPTH)
}

/// Whether `instruction` reads `this` through a field base (`FieldBase::THIS`): its field
/// lookup, or a field-site operand in one of its fields. An arrow's `this.x` compiles to a
/// field read of base `this` with no `LoadThis`, and that `this` is its maker's. A field that
/// is no operand but decodes as one only answers `true`, which keeps the closure on its
/// maker's environment.
pub(super) fn reads_this_field(code: &ResidualProgram, instruction: WideInstruction) -> bool {
    let site_base_is_this = |index: usize| {
        code.field_sites
            .get(index)
            .is_some_and(|site| site.base == FieldBase::THIS)
    };
    let lookup_reads_this = instruction.op().immediate_role() == ImmediateRole::FieldLookup
        && match instruction.field_lookup() {
            Some(FieldLookup::Atom { base, .. }) => base == FieldBase::THIS,
            Some(FieldLookup::Site(index)) => site_base_is_this(index),
            None => false,
        };
    lookup_reads_this
        || [instruction.a(), instruction.b(), instruction.c()]
            .into_iter()
            .any(|value| {
                let operand = Operand(value);
                operand.kind() == Some(OperandKind::Field)
                    && site_base_is_this(usize::from(operand.payload()))
            })
}
