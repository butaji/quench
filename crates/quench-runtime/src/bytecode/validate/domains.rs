use super::*;

mod immediates;
use immediates::*;

#[derive(Clone, Copy)]
pub(super) struct ValidationBounds {
    pub(super) registers: u16,
    pub(super) locals: u16,
    pub(super) functions: usize,
    pub(super) constants: usize,
    pub(super) environment_clones: usize,
    pub(super) atoms: usize,
    pub(super) field_sites: usize,
    pub(super) cache_sites: u16,
    pub(super) method_sites: usize,
    pub(super) object_sites: usize,
    pub(super) regexp_literal_sites: usize,
    pub(super) literal_templates: usize,
    pub(super) superinstructions: usize,
    pub(super) global_lexical: usize,
    pub(super) code_len: u32,
}

pub(super) fn field_domains_in_bounds(
    instruction: super::super::WideInstruction,
    bounds: ValidationBounds,
) -> bool {
    InstructionField::ALL.iter().copied().all(|field| {
        let value = instruction.field_value(field);
        let layout = instruction.op().field_layout(field);
        register_field_in_bounds(instruction, layout, value, bounds)
            .unwrap_or_else(|| operand_field_in_bounds(instruction, field, layout, value, bounds))
    })
}

/// The bounds of a field whose layout names a register, a cache site or a Wasm payload type, or
/// `None` for the other layouts, which `operand_field_in_bounds` checks.
fn register_field_in_bounds(
    instruction: super::super::WideInstruction,
    layout: FieldLayout,
    value: u16,
    bounds: ValidationBounds,
) -> Option<bool> {
    match layout {
        FieldLayout::ResultRegister => Some(result_register_in_bounds(instruction, bounds)),
        FieldLayout::Register | FieldLayout::WriteRegister | FieldLayout::ReadWriteRegister => {
            Some(register_in_bounds(Register::from_raw(value), bounds.registers, 0))
        }
        FieldLayout::RegisterWindowBase => {
            Some(register_window_base_in_bounds(instruction, Register::from_raw(value), bounds))
        }
        FieldLayout::LoopWindowBase => Some(register_window_in_bounds(
            Register::from_raw(value),
            u32::from(super::super::LOOP_WINDOW_LEN),
            bounds.registers,
        )),
        FieldLayout::WasmPayloadType => {
            Some(crate::staged::wasm_exception::PayloadType::of_code(value).is_some())
        }
        FieldLayout::OptionalRegister | FieldLayout::OptionalReadRegister => {
            Some(optional_register_in_bounds(instruction, bounds))
        }
        FieldLayout::CacheSiteIndex => Some(cache_in_bounds(value, bounds.cache_sites)),
        _ => None,
    }
}

/// Whether an operand field's value is in bounds for the registers, locals, constants and field sites.
fn operand_value_in_bounds(value: u16, bounds: ValidationBounds) -> bool {
    operand_in_bounds(
        value,
        bounds.registers,
        bounds.locals,
        bounds.constants,
        bounds.field_sites,
    )
}

/// Whether a binary operator field's value names an operator of the binary operator enum.
fn binary_operator_field_in_bounds(value: u16) -> bool {
    u32::from(value) <= crate::vm::operations::LAST_BINARY_OPERATOR
}

/// The bounds of the remaining field layouts: an operand, an index, a flag or an unused field.
fn operand_field_in_bounds(
    instruction: super::super::WideInstruction,
    field: InstructionField,
    layout: FieldLayout,
    value: u16,
    bounds: ValidationBounds,
) -> bool {
    match layout {
        FieldLayout::FunctionIndex => usize::from(value) < bounds.functions,
        FieldLayout::ElementCount => element_count_in_bounds(instruction, value, bounds),
        FieldLayout::Operand => operand_value_in_bounds(value, bounds),
        FieldLayout::NumericIndexOperand => numeric_index_operand_in_bounds(value, bounds),
        FieldLayout::BinaryOperator => binary_operator_field_in_bounds(value),
        FieldLayout::BooleanFlag => instruction.boolean_field(field).is_some(),
        FieldLayout::FieldBase => field_base_domain_in_bounds(instruction, bounds),
        FieldLayout::NumericLocalTarget => numeric_local_target_in_bounds(instruction, bounds),
        // Checked first by `register_field_in_bounds`, so never reached here.
        FieldLayout::ResultRegister
        | FieldLayout::Register
        | FieldLayout::WriteRegister
        | FieldLayout::ReadWriteRegister
        | FieldLayout::RegisterWindowBase
        | FieldLayout::LoopWindowBase
        | FieldLayout::WasmPayloadType
        | FieldLayout::OptionalRegister
        | FieldLayout::OptionalReadRegister
        | FieldLayout::CacheSiteIndex => true,
        // The associated window base owns the bounds check of a register count.
        FieldLayout::RegisterCount
        | FieldLayout::SignedConstant
        | FieldLayout::StaticOffset
        | FieldLayout::FieldLookupCacheSiteIndex
        | FieldLayout::Unused
        | FieldLayout::NumericLocalStoreMarker
        | FieldLayout::ConstructArguments
        | FieldLayout::WideIndexChunk => true,
    }
}

/// The result register's bound: a numeric local target bounds the local count, any other result
/// the register count.
pub(super) fn result_register_in_bounds(
    instruction: super::super::WideInstruction,
    bounds: ValidationBounds,
) -> bool {
    if let Some(local) = instruction.numeric_local_target() {
        local < bounds.locals
    } else {
        register_in_bounds(instruction.result_register(), bounds.registers, 0)
    }
}

/// Whether an `IteratorCall`'s window lies in the frame: its iterator, state and control at `A` to `A + 2`, and
/// its `b` results from `A + 4` on, which the operand fields do not name.
pub(super) fn iterator_call_window_in_bounds(
    instruction: super::super::WideInstruction,
    bounds: ValidationBounds,
) -> bool {
    instruction.op() != crate::bytecode::Op::IteratorCall
        || crate::bytecode::IteratorWindow::checked(
            instruction.register_a(),
            usize::from(instruction.element_count()),
            bounds.registers,
        ).is_some()
}

pub(super) fn optional_register_in_bounds(
    instruction: super::super::WideInstruction,
    bounds: ValidationBounds,
) -> bool {
    instruction
        .optional_register_b()
        .is_none_or(|register| register_in_bounds(register, bounds.registers, 0))
}

/// A constant window (`MakeConstArray`, `StringCaseIndex`): its count reaches that many
/// pool entries from the instruction's own index. A dense int switch's count is a case
/// count with no constant behind it (`IntCaseIndex`, whose immediate is the minimum).
pub(super) fn element_count_in_bounds(
    instruction: super::super::WideInstruction,
    value: u16,
    bounds: ValidationBounds,
) -> bool {
    use super::super::ImmediateRole as R;
    match instruction.op().immediate_role() {
        R::ConstantIndex => instruction
            .constant_index()
            .checked_add(usize::from(value))
            .is_some_and(|end| end <= bounds.constants),
        R::LayoutEncoded | R::Unused | R::EnvironmentCloneIndex | R::ClosureFunctionIndex | R::ArrayLength | R::IntCaseMinimum | R::AtomIndex | R::LocalSlot | R::GlobalLexicalIndex | R::FunctionNamePrefix | R::PropertyDefinitionMode | R::BooleanFlag | R::ArrayIndex | R::BinaryOperator | R::AdditionOperator | R::MultiplicationOperator | R::UnaryOperator | R::WasmSignatureIndex | R::WasmFunctionIndex | R::WasmSimdOperator | R::WasmMemoryLoadOperator | R::WasmMemoryStoreOperator | R::WasmMemoryOffset | R::WasmInstanceSlot | R::WasmAtomicOperator | R::WasmI32Immediate | R::WasmI32UnaryOperator | R::WasmI31Operator | R::WasmExternalConversion | R::WasmReferenceTarget | R::WasmNonNullCheck | R::WasmGcTypeIndex | R::WasmGcField | R::WasmExceptionFieldIndex | R::WasmI64BinaryOperator | R::WasmI64UnaryOperator | R::WasmScalarConversionOperator | R::WasmF32BinaryOperator | R::WasmF32UnaryOperator | R::WasmF64BinaryOperator | R::WasmF64UnaryOperator | R::TemplateSiteIndex | R::RegExpLiteralSiteIndex | R::LiteralTemplateIndex | R::JumpTarget | R::BranchTableCases | R::MethodSiteIndex | R::ObjectSiteIndex | R::SuperinstructionIndex | R::FieldLookup | R::WideInstructionIndex => true,
    }
}

pub(super) fn numeric_local_target_in_bounds(
    instruction: super::super::WideInstruction,
    bounds: ValidationBounds,
) -> bool {
    instruction.numeric_local_store_fields_valid()
        && instruction
            .numeric_local_store_target()
            .is_none_or(|target| register_in_bounds(target.register, bounds.registers, 0))
}

/// The integer and memory operators of a WebAssembly immediate, else the float ones, which
/// `immediate_domains_in_bounds` leaves to the WebAssembly front end.
#[cfg(feature = "wasm")]
pub(super) fn wasm_immediate_in_bounds(instruction: super::super::WideInstruction) -> bool {
    match instruction.op().immediate_role() {
        super::super::ImmediateRole::WasmSimdOperator => {
            crate::wasm::simd::SimdOperator::from_selector(instruction.imm()).is_some()
        }
        super::super::ImmediateRole::WasmAtomicOperator => {
            crate::wasm::atomic::AtomicOperator::from_tag(instruction.imm()).is_some()
        }
        super::super::ImmediateRole::WasmMemoryLoadOperator => {
            crate::wasm::memory::MemoryLoad::from_tag(instruction.imm()).is_some()
        }
        super::super::ImmediateRole::WasmMemoryStoreOperator => {
            crate::wasm::memory::MemoryStore::from_tag(instruction.imm()).is_some()
        }
        super::super::ImmediateRole::WasmI64BinaryOperator => {
            crate::wasm::integer::I64BinaryOperator::from_tag(instruction.imm()).is_some()
        }
        super::super::ImmediateRole::WasmI64UnaryOperator => {
            crate::wasm::integer::I64UnaryOperator::from_tag(instruction.imm()).is_some()
        }
        _ => wasm_float_immediate_in_bounds(instruction),
    }
}

/// The float and conversion operators of a WebAssembly immediate, else the reference ones.
#[cfg(feature = "wasm")]
pub(super) fn wasm_float_immediate_in_bounds(instruction: super::super::WideInstruction) -> bool {
    match instruction.op().immediate_role() {
        super::super::ImmediateRole::WasmScalarConversionOperator => {
            crate::wasm::conversion::ScalarConversionOperator::from_tag(instruction.imm()).is_some()
        }
        super::super::ImmediateRole::WasmF32BinaryOperator => {
            crate::wasm::float::F32BinaryOperator::from_tag(instruction.imm()).is_some()
        }
        super::super::ImmediateRole::WasmF32UnaryOperator => {
            crate::wasm::float::F32UnaryOperator::from_tag(instruction.imm()).is_some()
        }
        super::super::ImmediateRole::WasmF64BinaryOperator => {
            crate::wasm::float::F64BinaryOperator::from_tag(instruction.imm()).is_some()
        }
        super::super::ImmediateRole::WasmF64UnaryOperator => {
            crate::wasm::float::F64UnaryOperator::from_tag(instruction.imm()).is_some()
        }
        _ => wasm_reference_immediate_in_bounds(instruction),
    }
}

/// Whether a WebAssembly reference, field or exception immediate names a valid index or tag.
#[cfg(feature = "wasm")]
pub(super) fn wasm_reference_immediate_in_bounds(
    instruction: super::super::WideInstruction,
) -> bool {
    use super::super::ImmediateRole as R;
    match instruction.op().immediate_role() {
        super::super::ImmediateRole::WasmGcField => {
            crate::wasm::gc::GcField::from_tag(instruction.imm()).is_some()
        }
        super::super::ImmediateRole::WasmGcTypeIndex
        | super::super::ImmediateRole::WasmExceptionFieldIndex => true, // The attached graph owns this index domain.
        super::super::ImmediateRole::WasmNonNullCheck => {
            crate::wasm::reference::NonNullCheck::from_tag(instruction.imm()).is_some()
        }
        super::super::ImmediateRole::WasmReferenceTarget => {
            crate::wasm::reference::ReferenceTarget::from_tag(instruction.imm()).is_some()
        }
        super::super::ImmediateRole::WasmExternalConversion => {
            crate::wasm::reference::ExternalConversion::from_tag(instruction.imm()).is_some()
        }
        super::super::ImmediateRole::WasmI31Operator => {
            crate::wasm::i31::I31Operator::from_tag(instruction.imm()).is_some()
        }
        super::super::ImmediateRole::WasmI32UnaryOperator => {
            crate::wasm::integer::I32UnaryOperator::from_tag(instruction.imm()).is_some()
        }
        R::LayoutEncoded | R::Unused | R::ConstantIndex | R::EnvironmentCloneIndex | R::ClosureFunctionIndex | R::ArrayLength | R::IntCaseMinimum | R::AtomIndex | R::LocalSlot | R::GlobalLexicalIndex | R::FunctionNamePrefix | R::PropertyDefinitionMode | R::BooleanFlag | R::ArrayIndex | R::BinaryOperator | R::AdditionOperator | R::MultiplicationOperator | R::UnaryOperator | R::WasmSignatureIndex | R::WasmFunctionIndex | R::WasmSimdOperator | R::WasmMemoryLoadOperator | R::WasmMemoryStoreOperator | R::WasmMemoryOffset | R::WasmInstanceSlot | R::WasmAtomicOperator | R::WasmI32Immediate | R::WasmI64BinaryOperator | R::WasmI64UnaryOperator | R::WasmScalarConversionOperator | R::WasmF32BinaryOperator | R::WasmF32UnaryOperator | R::WasmF64BinaryOperator | R::WasmF64UnaryOperator | R::TemplateSiteIndex | R::RegExpLiteralSiteIndex | R::LiteralTemplateIndex | R::JumpTarget | R::BranchTableCases | R::MethodSiteIndex | R::ObjectSiteIndex | R::SuperinstructionIndex | R::FieldLookup | R::WideInstructionIndex => true,
    }
}

/// Whether a unary operator code names a unary operator, or a test or pattern operation the
/// residual compiler emits in its place.
pub(super) fn unary_operator_in_bounds(operator: u32) -> bool {
    operator <= oxc_ast::ast::UnaryOperator::Void as u32
        || matches!(
            operator,
            super::super::UNARY_TO_STRING_PRIMITIVE | super::super::UNARY_ADD_OPERAND_STRING
        )
        || super::super::typeof_test(operator).is_some()
        || operator == super::super::UNARY_TYPEOF_INDEX
        || super::super::array_pattern_test(operator).is_some()
        || operator == super::super::UNARY_FRESH_ARRAY_PATTERN
        || (super::super::UNARY_OP_SEQUENCE_LENGTH..=super::super::UNARY_OP_EXACT_NEG)
            .contains(&operator)
}

/// Whether a numeric fast path of `instruction` reads or writes an environment-owned slot of its
/// function: a local target, a local store, or an element load from a captured local operand.
pub(super) fn reads_environment_slot_on_numeric_path(
    function: &super::super::FunctionSlot,
    instruction: super::super::WideInstruction,
    captured: &[u16],
    slot_is_captured: bool,
) -> bool {
    instruction
        .numeric_local_target()
        .is_some_and(|target| captured.binary_search(&target).is_ok())
        || numeric_store_on_environment_slot(function, instruction, slot_is_captured)
        || numeric_element_load_on_environment_slot(function, instruction, captured)
}

/// Whether a numeric function stores to a captured local slot of `instruction` through its numeric path.
pub(super) fn numeric_store_on_environment_slot(
    function: &super::super::FunctionSlot,
    instruction: super::super::WideInstruction,
    slot_is_captured: bool,
) -> bool {
    let op = instruction.op();
    let relocatable = crate::staged::meaning_facts::is_relocatable_local_access(instruction);
    function.dispatch == super::super::DispatchClass::Numeric
        && ((relocatable && op.traits().has(Traits::LOCAL_SLOT_STORE) && slot_is_captured)
            || relocatable
                && !op.traits().has(Traits::LOCAL_SLOT_STORE)
                && instruction.numeric_local_store_target().is_some()
                && slot_is_captured)
}

/// Whether a numeric function loads an element through a captured local operand of `instruction`.
pub(super) fn numeric_element_load_on_environment_slot(
    function: &super::super::FunctionSlot,
    instruction: super::super::WideInstruction,
    captured: &[u16],
) -> bool {
    let op = instruction.op();
    function.dispatch == super::super::DispatchClass::Numeric
        && op.traits().has(Traits::ELEMENT_ACCESS)
        && !op.traits().has(Traits::ELEMENT_STORE)
        && [instruction.operand_b(), instruction.operand_c()]
            .into_iter()
            .any(|operand| {
                operand
                    .local_index()
                    .is_some_and(|slot| captured.binary_search(&slot).is_ok())
            })
}

pub(super) fn validate_capture_instruction(
    index: usize,
    function: &super::super::FunctionSlot,
    instruction: super::super::WideInstruction,
    captured: &[u16],
) -> Result<(), String> {
    let op = instruction.op();
    let local_slot = (op.traits().has(Traits::FRAME_LOCAL_LOAD)
        || op.traits().has(Traits::FRAME_LOCAL_STORE)
        || op.addresses_env_local())
    .then(|| instruction.local_slot());
    let slot_is_captured = local_slot.is_some_and(|slot| {
        u16::try_from(slot).is_ok_and(|slot| captured.binary_search(&slot).is_ok())
    });
    let environment_op = op.addresses_env_local();
    if environment_op && !slot_is_captured {
        return Err(format!(
            "function {index} has an environment-local operation for an uncaptured slot"
        ));
    }
    if reads_environment_slot_on_numeric_path(function, instruction, captured, slot_is_captured) {
        return Err(format!(
            "function {index} has a numeric local fast path for an environment-owned slot"
        ));
    }
    Ok(())
}

pub(super) fn validate_source_positions(
    index: usize,
    function: &super::super::FunctionSlot,
    code_len: u32,
    source_end: Option<usize>,
) -> Result<(), String> {
    // One decoding pass: entries strictly increase in pc, lie within the code and
    // within the compiled source, and the last decoded entry is the table's last.
    let mut previous_pc = None;
    let mut decoded_last = None;
    for entry in function.source_positions.iter() {
        if previous_pc.is_some_and(|pc| pc >= entry.pc)
            || entry.pc >= code_len
            || source_end.is_some_and(|end| entry.offset as usize > end)
        {
            return Err(format!("function {index} has invalid source positions"));
        }
        previous_pc = Some(entry.pc);
        decoded_last = Some(entry);
    }
    if decoded_last != function.source_positions.last() {
        return Err(format!("function {index} has invalid source positions"));
    }
    Ok(())
}

/// Whether the window of a `RegisterWindowBase` field, with its base `value`, lies in the frame and
/// matches the count its instruction's operation takes.
pub(super) fn register_window_base_in_bounds(
    instruction: super::super::WideInstruction,
    value: Register,
    bounds: ValidationBounds,
) -> bool {
    let window = instruction.register_window();
    (!instruction.op().traits().has(Traits::WASM_ATOMIC_WINDOW)
        || crate::wasm::atomic::AtomicOperator::from_tag(instruction.imm())
            .is_some_and(|operator| window.count == operator.input_count()))
        && (!instruction.op().traits().has(Traits::WASM_EXCEPTION_WINDOW)
            || window.count >= crate::wasm::tag::ExceptionInput::MIN_COUNT)
        && crate::staged::wasm_gc::GcStep::of(instruction.op()).is_none_or(|step| match step {
            crate::staged::wasm_gc::GcStep::StructNew { descriptor, .. } => {
                window.count >= u16::from(descriptor)
            }
            crate::staged::wasm_gc::GcStep::StructGet { .. }
            | crate::staged::wasm_gc::GcStep::StructSet
            | crate::staged::wasm_gc::GcStep::ArrayGet { .. }
            | crate::staged::wasm_gc::GcStep::ArraySet
            | crate::staged::wasm_gc::GcStep::ArrayLen
            | crate::staged::wasm_gc::GcStep::ArrayNew { .. }
            | crate::staged::wasm_gc::GcStep::ArraySegment { .. }
            | crate::staged::wasm_gc::GcStep::ArrayFill
            | crate::staged::wasm_gc::GcStep::ArrayCopy
            | crate::staged::wasm_gc::GcStep::GetDescriptor
            | crate::staged::wasm_gc::GcStep::Test { .. }
            | crate::staged::wasm_gc::GcStep::IsNull
            | crate::staged::wasm_gc::GcStep::AsNonNull
            | crate::staged::wasm_gc::GcStep::Equal
            | crate::staged::wasm_gc::GcStep::I31
            | crate::staged::wasm_gc::GcStep::ExternConversion => true,
        })
        && register_window_in_bounds(value, u32::from(window.count), bounds.registers)
}

/// Whether the field lookup of a `FieldBase` field names a field site, or a base and an atom with
/// a cache site, in bounds.
pub(super) fn field_base_domain_in_bounds(
    instruction: super::super::WideInstruction,
    bounds: ValidationBounds,
) -> bool {
    match instruction.field_lookup() {
        Some(super::super::FieldLookup::Site(site)) => site < bounds.field_sites,
        Some(super::super::FieldLookup::Atom {
            atom,
            base,
            cache_site,
        }) => {
            field_base_in_bounds(base.0, bounds.registers, bounds.locals)
                && atom_in_bounds(atom, bounds.atoms)
                && cache_in_bounds(cache_site, bounds.cache_sites)
        }
        None => false,
    }
}

pub(super) fn immediate_domains_in_bounds(
    instruction: super::super::WideInstruction,
    bounds: ValidationBounds,
) -> bool {
    use super::super::ImmediateRole as R;
    let role = instruction.op().immediate_role();
    match role {
        R::ConstantIndex => instruction.constant_index() < bounds.constants,
        R::EnvironmentCloneIndex => {
            instruction.environment_clone_index() < bounds.environment_clones
        }
        R::ClosureFunctionIndex => {
            (instruction.closure_function_index() as usize) < bounds.functions
        }
        R::LocalSlot => instruction.local_slot() < usize::from(bounds.locals),
        R::GlobalLexicalIndex => (instruction.imm() as usize) < bounds.global_lexical,
        R::AtomIndex => atom_in_bounds(instruction.atom_index(), bounds.atoms),
        R::ArrayIndex => instruction.array_index() != super::super::ARRAY_INDEX_SENTINEL,
        R::ArrayLength => instruction.array_length() <= super::super::MAX_ARRAY_LENGTH,
        _ => site_immediate_in_bounds(instruction, role, bounds),
    }
}

pub(super) fn packed_layout_domains_in_bounds(
    instruction: super::super::WideInstruction,
    bounds: ValidationBounds,
) -> bool {
    match instruction.op().immediate_layout() {
        ImmediateLayout::CaptureDepthAndSlot => {
            usize::from(instruction.capture_depth()) < bounds.functions
        }
        ImmediateLayout::CallWindow
        | ImmediateLayout::CallWindowWithEvalFlags
        | ImmediateLayout::SingleArgumentCallWindowWithEvalFlags => {
            let window = instruction.call_window();
            let layout = instruction.op().immediate_layout();
            (layout != ImmediateLayout::SingleArgumentCallWindowWithEvalFlags
                || window.count == super::super::SINGLE_ARGUMENT_CALL_ARGUMENT_COUNT)
                && register_window_in_bounds(window.base, u32::from(window.count), bounds.registers)
        }
        ImmediateLayout::ConstructCountAndFlags => match instruction.construct_arguments() {
            super::super::ConstructArguments::Registers(window) => {
                register_window_in_bounds(window.base, u32::from(window.count), bounds.registers)
            }
            super::super::ConstructArguments::Array(register) => {
                register_in_bounds(register, bounds.registers, 0)
            }
        },
        ImmediateLayout::RegisterPair => {
            let (first, second) = instruction.register_pair();
            register_in_bounds(first, bounds.registers, 0)
                && register_in_bounds(second, bounds.registers, 0)
        }
        ImmediateLayout::Scalar => true,
    }
}

pub(super) fn object_site_instruction_valid(
    instruction: super::super::WideInstruction,
    object_sites: &[super::super::ObjectSite],
    registers: u16,
) -> bool {
    match instruction.op() {
        op if op.traits().has(Traits::RETURNING_OBJECT) => object_sites
            .get(instruction.object_site_index())
            .is_some_and(|site| site.atoms.len() == super::super::INLINE_OBJECT_SITE_ATOMS),
        op if op.traits().has(Traits::RETURNING_OBJECT_LITERAL) => {
            let Some(site) = object_sites.get(instruction.object_site_index()) else {
                return false;
            };
            let window = instruction.register_window();
            let mut atoms = FxHashSet::default();
            // `MakeObject2` holds the two-field literal; any other nonempty width up to the
            // window is this one's.
            (window.count == 1
                || usize::from(window.count) > super::super::INLINE_OBJECT_SITE_ATOMS)
                && site.atoms.len() == usize::from(window.count)
                && site.atoms.iter().all(|atom| atoms.insert(*atom))
                && register_window_in_bounds(window.base, u32::from(window.count), registers)
        }
        _ => true,
    }
}
