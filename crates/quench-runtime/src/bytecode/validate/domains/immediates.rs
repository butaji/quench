use super::*;

/// The bounds of the site and jump immediates; the others are `operator_immediate_in_bounds`.
pub(super) fn site_immediate_in_bounds(
    instruction: super::super::super::WideInstruction,
    role: super::super::super::ImmediateRole,
    bounds: ValidationBounds,
) -> bool {
    use super::super::super::ImmediateRole as R;
    match role {
        R::MethodSiteIndex => instruction.method_site_index() < bounds.method_sites,
        R::ObjectSiteIndex => instruction.object_site_index() < bounds.object_sites,
        R::RegExpLiteralSiteIndex => {
            instruction.regexp_literal_site_index() < bounds.regexp_literal_sites
        }
        R::LiteralTemplateIndex => instruction.literal_template_index() < bounds.literal_templates,
        R::SuperinstructionIndex => instruction.superinstruction_index() < bounds.superinstructions,
        R::JumpTarget => instruction.jump_target() < bounds.code_len,
        _ => operator_immediate_in_bounds(instruction, role),
    }
}

/// The bounds of the operator, flag and role immediates.
pub(super) fn operator_immediate_in_bounds(
    instruction: super::super::super::WideInstruction,
    role: super::super::super::ImmediateRole,
) -> bool {
    use super::super::super::ImmediateRole as R;
    match role {
        R::BooleanFlag => instruction.boolean_flag().is_some(),
        R::BinaryOperator => {
            instruction.binary_operator() <= crate::vm::operations::LAST_BINARY_OPERATOR
        }
        R::AdditionOperator | R::MultiplicationOperator => role
            .fixed_binary_operator()
            .is_some_and(|code| instruction.binary_operator() == code),
        R::UnaryOperator => unary_operator_in_bounds(instruction.unary_operator()),
        R::FunctionNamePrefix => {
            instruction.function_name_prefix() <= super::super::super::FUNCTION_NAME_PREFIX_SETTER
        }
        R::PropertyDefinitionMode => instruction.property_definition_mode().is_some(),
        _ => remaining_role_in_bounds(instruction, role),
    }
}

/// Whether a role's bounds its callers check, so that the immediate itself is in bounds.
/// Control-flow validation bounds the entries and checks that each is a jump; the remaining
/// roles are bounded by the site, index and register checks of their callers.
fn bounded_by_callers(role: super::super::super::ImmediateRole) -> bool {
    use super::super::super::ImmediateRole as R;
    match role {
        R::IntCaseMinimum
        | R::BranchTableCases
        | R::FieldLookup
        | R::WasmSignatureIndex
        | R::WasmFunctionIndex
        | R::LayoutEncoded
        | R::TemplateSiteIndex
        | R::Unused
        | R::WideInstructionIndex
        | R::ConstantIndex
        | R::EnvironmentCloneIndex
        | R::ClosureFunctionIndex
        | R::ArrayLength
        | R::AtomIndex
        | R::LocalSlot
        | R::GlobalLexicalIndex
        | R::ArrayIndex
        | R::RegExpLiteralSiteIndex
        | R::LiteralTemplateIndex
        | R::JumpTarget
        | R::MethodSiteIndex
        | R::ObjectSiteIndex
        | R::SuperinstructionIndex => true,
        _ => false,
    }
}

/// The roles the operator arms do not name. Those bounded by their callers are in bounds; the
/// WebAssembly roles are the WebAssembly front end's.
#[cfg(feature = "wasm")]
fn remaining_role_in_bounds(
    instruction: super::super::super::WideInstruction,
    role: super::super::super::ImmediateRole,
) -> bool {
    bounded_by_callers(role) || wasm_immediate_in_bounds(instruction)
}

/// Without the WebAssembly frontend no record names a Wasm role: the image's compiler validated
/// them, and this build runs the image's code, not its module bytes.
#[cfg(not(feature = "wasm"))]
fn remaining_role_in_bounds(
    _instruction: super::super::super::WideInstruction,
    _role: super::super::super::ImmediateRole,
) -> bool {
    true
}
