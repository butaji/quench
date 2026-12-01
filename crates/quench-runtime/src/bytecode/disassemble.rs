mod named_fields;
use super::ResidualProgram;
use super::instruction::WideInstruction;
use super::{FieldLayout, ImmediateLayout, ImmediateRole, InstructionField, Operand, OperandKind};
use named_fields::write_named_field;
use std::fmt::{self, Write};

impl ResidualProgram {
    pub fn disassemble(&self) -> String {
        let mut output = String::new();
        self.compile_released();
        for (id, function) in self.functions.iter().enumerate() {
            let name = function
                .name
                .map(|atom| self.atoms[atom as usize].as_ref())
                .unwrap_or("<anonymous>");
            let _ = writeln!(
                output,
                "function {id} {name} params={} locals={} registers={} dispatch={:?}",
                function.params, function.locals, function.registers, function.dispatch
            );
            for (pc, packed) in function.code.iter().enumerate() {
                let instruction = if packed.is_wide() {
                    function.wide.get(packed.wide_index()).copied()
                } else {
                    Some(packed.as_wide())
                };
                let Some(instruction) = instruction else {
                    let _ = writeln!(output, "  {pc:04} <invalid wide instruction>");
                    continue;
                };
                let _ = write!(output, "  {pc:04} ");
                let _ = write_instruction(&mut output, instruction);
                let _ = writeln!(output);
            }
        }
        for (id, site) in self.superinstructions.iter().enumerate() {
            let _ = writeln!(output, "superinstruction {id}");
            for instruction in site.wide {
                let _ = write!(output, "  ");
                let _ = write_instruction(&mut output, instruction);
                let _ = writeln!(output);
            }
        }
        output
    }
}

fn write_instruction(output: &mut String, instruction: WideInstruction) -> fmt::Result {
    write!(output, "{:?}", instruction.op())?;
    write_result(output, instruction)?;
    for &field in InstructionField::ALL {
        write_field(output, instruction, field)?;
    }
    write_immediate(output, instruction)
}

fn write_result(output: &mut String, instruction: WideInstruction) -> fmt::Result {
    if !instruction.op().has_result_register() {
        return Ok(());
    }
    write!(output, " result={}", instruction.result_register())?;
    if instruction.returns_from_frame() {
        write!(output, " return")?;
    }
    if instruction.writes_current_this() {
        write!(output, " set-this")?;
    }
    if instruction.writes_numeric_local() {
        write!(output, " numeric-local")?;
    }
    Ok(())
}

fn write_field(
    output: &mut String,
    instruction: WideInstruction,
    field: InstructionField,
) -> fmt::Result {
    let layout = instruction.op().field_layout(field);
    if skip_field(layout) {
        return Ok(());
    }
    match layout {
        FieldLayout::Register
        | FieldLayout::RegisterWindowBase
        | FieldLayout::RegisterCount
        | FieldLayout::ResultRegister
        | FieldLayout::WriteRegister
        | FieldLayout::ReadWriteRegister
        | FieldLayout::OptionalRegister
        | FieldLayout::OptionalReadRegister
        | FieldLayout::FunctionIndex
        | FieldLayout::ElementCount
        | FieldLayout::SignedConstant
        | FieldLayout::WasmPayloadType
        | FieldLayout::CacheSiteIndex
        | FieldLayout::StaticOffset
        | FieldLayout::WideIndexChunk
        | FieldLayout::BooleanFlag => write_scalar_field(output, instruction, field, layout),
        FieldLayout::Operand | FieldLayout::NumericIndexOperand => {
            write_operand_field(output, instruction, field)
        }
        FieldLayout::BinaryOperator | FieldLayout::NumericLocalTarget => {
            write_operator_field(output, instruction, layout)
        }
        FieldLayout::Unused
        | FieldLayout::NumericLocalStoreMarker
        | FieldLayout::ConstructArguments
        | FieldLayout::FieldBase
        | FieldLayout::FieldLookupCacheSiteIndex => Ok(()),
    }
}

/// Writes the binary operator or the numeric local update target of an instruction.
fn write_operator_field(
    output: &mut String,
    instruction: WideInstruction,
    layout: FieldLayout,
) -> fmt::Result {
    if layout == FieldLayout::BinaryOperator {
        return write!(output, " operator={}", instruction.binary_operator_field());
    }
    write!(
        output,
        " local-update={:?}",
        instruction.numeric_local_store_target()
    )
}

fn skip_field(layout: FieldLayout) -> bool {
    matches!(
        layout,
        FieldLayout::Unused
            | FieldLayout::NumericLocalStoreMarker
            | FieldLayout::FieldBase
            | FieldLayout::FieldLookupCacheSiteIndex
    ) || layout == FieldLayout::ResultRegister
}

fn write_scalar_field(
    output: &mut String,
    instruction: WideInstruction,
    field: InstructionField,
    layout: FieldLayout,
) -> fmt::Result {
    if layout.is_register_field() {
        return write!(
            output,
            " {}={}",
            field_name(field),
            instruction.field_value(field)
        );
    }
    match (field, layout) {
        (
            InstructionField::B,
            FieldLayout::OptionalRegister | FieldLayout::OptionalReadRegister,
        ) => {
            write!(output, " b={:?}", instruction.optional_register_b())
        }
        (InstructionField::B, FieldLayout::FunctionIndex) => {
            write!(output, " b=function:{}", instruction.known_function_index())
        }
        (InstructionField::B, FieldLayout::ElementCount) => {
            write!(output, " elements={}", instruction.element_count())
        }
        (InstructionField::C, FieldLayout::CacheSiteIndex) => {
            write!(output, " cache={}", instruction.cache_site_index())
        }
        (InstructionField::C, FieldLayout::StaticOffset) => {
            write!(
                output,
                " offset={}",
                instruction.field_value(InstructionField::C)
            )
        }
        _ => write_named_field(output, instruction, field, layout),
    }
}

fn write_operand_field(
    output: &mut String,
    instruction: WideInstruction,
    field: InstructionField,
) -> fmt::Result {
    match field {
        InstructionField::B => write!(output, " b={}", DisplayOperand(instruction.operand_b())),
        InstructionField::C => write!(output, " c={}", DisplayOperand(instruction.operand_c())),
        InstructionField::A => Ok(()),
    }
}

fn write_immediate(output: &mut String, instruction: WideInstruction) -> fmt::Result {
    match instruction.op().immediate_layout() {
        ImmediateLayout::CaptureDepthAndSlot => write!(
            output,
            " capture={}:{}",
            instruction.capture_depth(),
            instruction.capture_slot()
        ),
        ImmediateLayout::CallWindow
        | ImmediateLayout::CallWindowWithEvalFlags
        | ImmediateLayout::SingleArgumentCallWindowWithEvalFlags => {
            let window = instruction.call_window();
            write!(output, " args={}+{}", window.base, window.count)?;
            if instruction.op().is_call_with_eval_flags() {
                write!(
                    output,
                    " direct-eval={} parameter-eval={}",
                    instruction.direct_eval(),
                    instruction.parameter_eval()
                )?;
            }
            Ok(())
        }
        ImmediateLayout::ConstructCountAndFlags => {
            write!(output, " construct={:?}", instruction.construct_arguments())?;
            write!(output, " super={}", instruction.is_super_construct())
        }
        ImmediateLayout::RegisterPair => {
            let (first, second) = instruction.register_pair();
            write!(output, " registers={first},{second}")
        }
        ImmediateLayout::Scalar => write_scalar_immediate(output, instruction),
    }
}

/// Whether `role` is an immediate that names an index into a table of the program.
fn is_index_immediate(role: ImmediateRole) -> bool {
    matches!(
        role,
        ImmediateRole::ConstantIndex
            | ImmediateRole::ClosureFunctionIndex
            | ImmediateRole::EnvironmentCloneIndex
            | ImmediateRole::AtomIndex
            | ImmediateRole::LocalSlot
            | ImmediateRole::GlobalLexicalIndex
            | ImmediateRole::TemplateSiteIndex
            | ImmediateRole::RegExpLiteralSiteIndex
            | ImmediateRole::LiteralTemplateIndex
            | ImmediateRole::MethodSiteIndex
            | ImmediateRole::ObjectSiteIndex
            | ImmediateRole::SuperinstructionIndex
    )
}

fn write_scalar_immediate(output: &mut String, instruction: WideInstruction) -> fmt::Result {
    match instruction.op().immediate_role() {
        ImmediateRole::Unused => Ok(()),
        ImmediateRole::LayoutEncoded => write!(output, " imm={}", instruction.imm()),
        ImmediateRole::FieldLookup => write!(output, " lookup={:?}", instruction.field_lookup()),
        role if is_index_immediate(role) => write_index_immediate(output, instruction),
        _ => write_scalar_value(output, instruction),
    }
}

fn write_index_immediate(output: &mut String, instruction: WideInstruction) -> fmt::Result {
    match instruction.op().immediate_role() {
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
        ImmediateRole::AtomIndex => write!(output, " atom={}", instruction.atom_index()),
        ImmediateRole::LocalSlot => write!(output, " local={}", instruction.local_slot()),
        _ => write_site_index_immediate(output, instruction),
    }
}

/// Writes the immediate of an instruction that names a site, a template or a global slot.
fn write_site_index_immediate(output: &mut String, instruction: WideInstruction) -> fmt::Result {
    match instruction.op().immediate_role() {
        ImmediateRole::TemplateSiteIndex => {
            write!(
                output,
                " template-site={}",
                instruction.template_site_index()
            )
        }
        ImmediateRole::RegExpLiteralSiteIndex => {
            write!(
                output,
                " regexp-literal-site={}",
                instruction.regexp_literal_site_index()
            )
        }
        ImmediateRole::LiteralTemplateIndex => {
            write!(
                output,
                " literal-template={}",
                instruction.literal_template_index()
            )
        }
        ImmediateRole::MethodSiteIndex => {
            write!(output, " method-site={}", instruction.method_site_index())
        }
        ImmediateRole::ObjectSiteIndex => {
            write!(output, " object-site={}", instruction.object_site_index())
        }
        _ => write_superinstruction_immediate(output, instruction),
    }
}

/// Writes the superinstruction or global lexical index immediate of an instruction.
fn write_superinstruction_immediate(
    output: &mut String,
    instruction: WideInstruction,
) -> fmt::Result {
    match instruction.op().immediate_role() {
        ImmediateRole::SuperinstructionIndex => {
            write!(
                output,
                " superinstruction={}",
                instruction.superinstruction_index()
            )
        }
        ImmediateRole::GlobalLexicalIndex => {
            write!(output, " global-lexical={}", instruction.imm())
        }
        _ => Ok(()),
    }
}

fn write_scalar_value(output: &mut String, instruction: WideInstruction) -> fmt::Result {
    match instruction.op().immediate_role() {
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
        ImmediateRole::BinaryOperator
        | ImmediateRole::AdditionOperator
        | ImmediateRole::MultiplicationOperator => {
            write!(output, " operator={}", instruction.binary_operator())
        }
        ImmediateRole::UnaryOperator => {
            write!(output, " operator={}", instruction.unary_operator())
        }
        ImmediateRole::JumpTarget => write!(output, " target={}", instruction.jump_target()),
        ImmediateRole::BranchTableCases => write!(output, " cases={}", instruction.imm()),
        _ => write_wasm_scalar_value(output, instruction),
    }
}

/// The operator, tag or field a Wasm immediate names, for `write_scalar_value`.
fn write_wasm_scalar_value(output: &mut String, instruction: WideInstruction) -> fmt::Result {
    match instruction.op().immediate_role() {
        ImmediateRole::WasmSimdOperator => write!(
            output,
            " operator={:?}",
            crate::wasm::simd::SimdOperator::from_selector(instruction.imm())
        ),
        ImmediateRole::WasmAtomicOperator => write!(
            output,
            " operator={:?}",
            crate::wasm::atomic::AtomicOperator::from_tag(instruction.imm())
        ),
        ImmediateRole::WasmMemoryLoadOperator => write!(
            output,
            " operator={:?}",
            crate::wasm::memory::MemoryLoad::from_tag(instruction.imm())
        ),
        ImmediateRole::WasmMemoryStoreOperator => write!(
            output,
            " operator={:?}",
            crate::wasm::memory::MemoryStore::from_tag(instruction.imm())
        ),
        ImmediateRole::WasmI64BinaryOperator => write!(
            output,
            " operator={:?}",
            crate::wasm::integer::I64BinaryOperator::from_tag(instruction.imm())
        ),
        _ => write_wasm_operator_tail(output, instruction),
    }
}

/// The second half of the operator names of a Wasm immediate, for `write_wasm_scalar_value`.
fn write_wasm_operator_tail(output: &mut String, instruction: WideInstruction) -> fmt::Result {
    match instruction.op().immediate_role() {
        ImmediateRole::WasmScalarConversionOperator => write!(
            output,
            " operator={:?}",
            crate::wasm::conversion::ScalarConversionOperator::from_tag(instruction.imm())
        ),
        ImmediateRole::WasmF32BinaryOperator => write!(
            output,
            " operator={:?}",
            crate::wasm::float::F32BinaryOperator::from_tag(instruction.imm())
        ),
        ImmediateRole::WasmF32UnaryOperator => write!(
            output,
            " operator={:?}",
            crate::wasm::float::F32UnaryOperator::from_tag(instruction.imm())
        ),
        ImmediateRole::WasmF64BinaryOperator => write!(
            output,
            " operator={:?}",
            crate::wasm::float::F64BinaryOperator::from_tag(instruction.imm())
        ),
        ImmediateRole::WasmF64UnaryOperator => write!(
            output,
            " operator={:?}",
            crate::wasm::float::F64UnaryOperator::from_tag(instruction.imm())
        ),
        ImmediateRole::WasmI64UnaryOperator => write!(
            output,
            " operator={:?}",
            crate::wasm::integer::I64UnaryOperator::from_tag(instruction.imm())
        ),

        _ => write_wasm_tag_value(output, instruction),
    }
}

/// The tag, index or field a Wasm immediate of a reference, exception or GC instruction names.
fn write_wasm_tag_value(output: &mut String, instruction: WideInstruction) -> fmt::Result {
    match instruction.op().immediate_role() {
        ImmediateRole::WasmGcField => write!(
            output,
            " field={:?}",
            crate::wasm::gc::GcField::from_tag(instruction.imm())
        ),
        ImmediateRole::WasmExceptionFieldIndex => write!(output, " payload={}", instruction.imm()),
        ImmediateRole::WasmGcTypeIndex => write!(output, " type={}", instruction.imm()),
        ImmediateRole::WasmNonNullCheck => write!(
            output,
            " check={:?}",
            crate::wasm::reference::NonNullCheck::from_tag(instruction.imm())
        ),
        _ => write_wasm_reference_value(output, instruction),
    }
}

/// The target, conversion or operator of a Wasm reference, i31 or integer immediate.
fn write_wasm_reference_value(output: &mut String, instruction: WideInstruction) -> fmt::Result {
    match instruction.op().immediate_role() {
        #[cfg(feature = "wasm")]
        ImmediateRole::WasmReferenceTarget => write!(
            output,
            " target={:?}",
            crate::wasm::reference::ReferenceTarget::from_tag(instruction.imm())
                .and_then(|target| target.reference_type())
        ),
        #[cfg(not(feature = "wasm"))]
        ImmediateRole::WasmReferenceTarget => write!(output, " target={}", instruction.imm()),
        ImmediateRole::WasmExternalConversion => write!(
            output,
            " conversion={:?}",
            crate::wasm::reference::ExternalConversion::from_tag(instruction.imm())
        ),
        ImmediateRole::WasmI31Operator => write!(
            output,
            "{:?}",
            crate::wasm::i31::I31Operator::from_tag(instruction.imm())
        ),
        ImmediateRole::WasmI32UnaryOperator => write!(
            output,
            " operator={:?}",
            crate::wasm::integer::I32UnaryOperator::from_tag(instruction.imm())
        ),
        _ => Ok(()),
    }
}

fn field_name(field: InstructionField) -> &'static str {
    match field {
        InstructionField::A => "a",
        InstructionField::B => "b",
        InstructionField::C => "c",
    }
}

struct DisplayOperand(Operand);

impl fmt::Display for DisplayOperand {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        let operand = self.0;
        match operand.kind() {
            Some(OperandKind::Register) => write!(output, "r{}", operand.payload()),
            Some(OperandKind::Constant) => write!(output, "constant:{}", operand.payload()),
            Some(OperandKind::Field) => write!(output, "field:{}", operand.payload()),
            Some(OperandKind::Local) => write!(output, "local:{}", operand.payload()),
            None => write!(output, "invalid:{}", operand.0),
        }
    }
}

impl WideInstruction {
    /// The instruction as `QUENCH_TRACE=bytecode` prints it (the lane plan's column).
    pub fn text(self) -> String {
        let mut output = String::new();
        let _ = write_instruction(&mut output, self);
        output
    }
}
