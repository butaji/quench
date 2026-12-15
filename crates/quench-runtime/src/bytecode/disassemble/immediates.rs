use crate::bytecode::ImmediateRole;
use crate::bytecode::instruction::WideInstruction;
use std::fmt::{self, Write};

/// Writes the immediate of a scalar layout by its role: an index into a table of the program, a
/// site, an operator, a flag or a Wasm tag. A role with no text of its own writes nothing.
pub(super) fn write_scalar_immediate(output: &mut String, instruction: WideInstruction) -> fmt::Result {
    let role = instruction.op().immediate_role();
    let writers: [ImmediateWriter; 8] = [
        program_immediate,
        site_immediate,
        control_immediate,
        operator_immediate,
        wasm_integer_immediate,
        wasm_arithmetic_immediate,
        wasm_float_immediate,
        wasm_reference_immediate,
    ];
    writers
        .iter()
        .find_map(|write| write(&mut *output, role, instruction))
        .unwrap_or(Ok(()))
}

/// Writes one immediate role's text, or returns `None` when the role belongs to another group.
type ImmediateWriter = fn(&mut String, ImmediateRole, WideInstruction) -> Option<fmt::Result>;

/// Indices into the program's own tables: fields, constants, closures, atoms and locals.
fn program_immediate(
    output: &mut String,
    role: ImmediateRole,
    instruction: WideInstruction,
) -> Option<fmt::Result> {
    Some(match role {
        ImmediateRole::LayoutEncoded => write!(output, " imm={}", instruction.imm()),
        ImmediateRole::FieldLookup => write!(output, " lookup={:?}", instruction.field_lookup()),
        ImmediateRole::ConstantIndex => {
            write!(output, " constant={}", instruction.constant_index())
        }
        ImmediateRole::EnvironmentCloneIndex => write!(
            output,
            " environment-clone={}",
            instruction.environment_clone_index()
        ),
        ImmediateRole::ClosureFunctionIndex => {
            write!(output, " function={}", instruction.closure_function_index())
        }
        ImmediateRole::AtomIndex => write!(output, " atom={}", instruction.atom_index().raw()),
        ImmediateRole::LocalSlot => write!(output, " local={}", instruction.local_slot()),
        _ => return None,
    })
}

/// Indices of the program's literal and site records.
fn site_immediate(
    output: &mut String,
    role: ImmediateRole,
    instruction: WideInstruction,
) -> Option<fmt::Result> {
    Some(match role {
        ImmediateRole::TemplateSiteIndex => {
            write!(
                output,
                " template-site={}",
                instruction.template_site_index()
            )
        }
        ImmediateRole::RegExpLiteralSiteIndex => write!(
            output,
            " regexp-literal-site={}",
            instruction.regexp_literal_site_index()
        ),
        ImmediateRole::LiteralTemplateIndex => write!(
            output,
            " literal-template={}",
            instruction.literal_template_index()
        ),
        ImmediateRole::GlobalLexicalIndex => {
            write!(output, " global-lexical={}", instruction.imm())
        }
        _ => return dispatch_site_immediate(output, role, instruction),
    })
}

/// The indices of the program's call, object and superinstruction records.
fn dispatch_site_immediate(
    output: &mut String,
    role: ImmediateRole,
    instruction: WideInstruction,
) -> Option<fmt::Result> {
    Some(match role {
        ImmediateRole::MethodSiteIndex => {
            write!(output, " method-site={}", instruction.method_site_index())
        }
        ImmediateRole::ObjectSiteIndex => {
            write!(output, " object-site={}", instruction.object_site_index())
        }
        ImmediateRole::SuperinstructionIndex => write!(
            output,
            " superinstruction={}",
            instruction.superinstruction_index()
        ),
        _ => return None,
    })
}

/// Lengths, indices, flags, names and jump targets of control and declaration instructions.
fn control_immediate(
    output: &mut String,
    role: ImmediateRole,
    instruction: WideInstruction,
) -> Option<fmt::Result> {
    Some(match role {
        ImmediateRole::ArrayLength => write!(output, " length={}", instruction.array_length()),
        ImmediateRole::IntCaseMinimum => write!(output, " minimum={}", instruction.imm() as i32),
        ImmediateRole::FunctionNamePrefix => {
            write!(
                output,
                " name-prefix={}",
                instruction.function_name_prefix()
            )
        }
        ImmediateRole::PropertyDefinitionMode => write!(
            output,
            " definition={:?}",
            instruction.property_definition_mode()
        ),
        ImmediateRole::BooleanFlag => write!(output, " flag={:?}", instruction.boolean_flag()),
        ImmediateRole::ArrayIndex => write!(output, " index={}", instruction.array_index()),
        ImmediateRole::JumpTarget => write!(output, " target={}", instruction.jump_target()),
        ImmediateRole::BranchTableCases => write!(output, " cases={}", instruction.imm()),
        _ => return None,
    })
}

/// The arithmetic operator of a binary, addition, multiplication or unary instruction.
fn operator_immediate(
    output: &mut String,
    role: ImmediateRole,
    instruction: WideInstruction,
) -> Option<fmt::Result> {
    Some(match role {
        ImmediateRole::BinaryOperator
        | ImmediateRole::AdditionOperator
        | ImmediateRole::MultiplicationOperator => {
            write!(output, " operator={}", instruction.binary_operator())
        }
        ImmediateRole::UnaryOperator => {
            write!(output, " operator={}", instruction.unary_operator())
        }
        _ => return None,
    })
}

/// The integer, SIMD, atomic and memory operators of a Wasm instruction, by their tags.
fn wasm_integer_immediate(
    output: &mut String,
    role: ImmediateRole,
    instruction: WideInstruction,
) -> Option<fmt::Result> {
    let imm = instruction.imm();
    Some(match role {
        ImmediateRole::WasmSimdOperator => write!(
            output,
            " operator={:?}",
            crate::wasm::simd::SimdOperator::from_selector(imm)
        ),
        ImmediateRole::WasmAtomicOperator => write!(
            output,
            " operator={:?}",
            crate::wasm::atomic::AtomicOperator::from_tag(imm)
        ),
        ImmediateRole::WasmMemoryLoadOperator => write!(
            output,
            " operator={:?}",
            crate::wasm::memory::MemoryLoad::from_tag(imm)
        ),
        ImmediateRole::WasmMemoryStoreOperator => write!(
            output,
            " operator={:?}",
            crate::wasm::memory::MemoryStore::from_tag(imm)
        ),
        _ => return None,
    })
}

/// The integer arithmetic and scalar conversion operators of a Wasm instruction, by their tags.
fn wasm_arithmetic_immediate(
    output: &mut String,
    role: ImmediateRole,
    instruction: WideInstruction,
) -> Option<fmt::Result> {
    let imm = instruction.imm();
    Some(match role {
        ImmediateRole::WasmI64BinaryOperator => write!(
            output,
            " operator={:?}",
            crate::wasm::integer::I64BinaryOperator::from_tag(imm)
        ),
        ImmediateRole::WasmI64UnaryOperator => write!(
            output,
            " operator={:?}",
            crate::wasm::integer::I64UnaryOperator::from_tag(imm)
        ),
        ImmediateRole::WasmI32UnaryOperator => write!(
            output,
            " operator={:?}",
            crate::wasm::integer::I32UnaryOperator::from_tag(imm)
        ),
        ImmediateRole::WasmScalarConversionOperator => write!(
            output,
            " operator={:?}",
            crate::wasm::conversion::ScalarConversionOperator::from_tag(imm)
        ),
        _ => return None,
    })
}

/// The f32, f64 and i31 operators of a Wasm instruction, by their tags.
fn wasm_float_immediate(
    output: &mut String,
    role: ImmediateRole,
    instruction: WideInstruction,
) -> Option<fmt::Result> {
    let imm = instruction.imm();
    Some(match role {
        ImmediateRole::WasmF32BinaryOperator => write!(
            output,
            " operator={:?}",
            crate::wasm::float::F32BinaryOperator::from_tag(imm)
        ),
        ImmediateRole::WasmF32UnaryOperator => write!(
            output,
            " operator={:?}",
            crate::wasm::float::F32UnaryOperator::from_tag(imm)
        ),
        ImmediateRole::WasmF64BinaryOperator => write!(
            output,
            " operator={:?}",
            crate::wasm::float::F64BinaryOperator::from_tag(imm)
        ),
        ImmediateRole::WasmF64UnaryOperator => write!(
            output,
            " operator={:?}",
            crate::wasm::float::F64UnaryOperator::from_tag(imm)
        ),
        ImmediateRole::WasmI31Operator => {
            write!(output, "{:?}", crate::wasm::i31::I31Operator::from_tag(imm))
        }
        _ => return None,
    })
}

/// The GC, exception, reference and conversion immediates of a Wasm instruction.
fn wasm_reference_immediate(
    output: &mut String,
    role: ImmediateRole,
    instruction: WideInstruction,
) -> Option<fmt::Result> {
    let imm = instruction.imm();
    Some(match role {
        ImmediateRole::WasmExceptionFieldIndex => write!(output, " payload={imm}"),
        ImmediateRole::WasmGcTypeIndex => write!(output, " type={imm}"),
        ImmediateRole::WasmGcField => write!(
            output,
            " field={:?}",
            crate::wasm::gc::GcField::from_tag(imm)
        ),
        ImmediateRole::WasmNonNullCheck => write!(
            output,
            " check={:?}",
            crate::wasm::reference::NonNullCheck::from_tag(imm)
        ),
        #[cfg(feature = "wasm")]
        ImmediateRole::WasmReferenceTarget => write!(
            output,
            " target={:?}",
            crate::wasm::reference::ReferenceTarget::from_tag(imm)
                .and_then(|target| target.reference_type())
        ),
        #[cfg(not(feature = "wasm"))]
        ImmediateRole::WasmReferenceTarget => write!(output, " target={imm}"),
        ImmediateRole::WasmExternalConversion => write!(
            output,
            " conversion={:?}",
            crate::wasm::reference::ExternalConversion::from_tag(imm)
        ),
        _ => return None,
    })
}
