#[path = "activation_layout.rs"] mod activation_layout;
use super::control_flow::instruction_at;
use super::{
    FieldBase, FieldLayout, ImmediateLayout, InstructionField, Operand, OperandKind,
    REGISTER_MASK, Register, ResidualProgram, Traits,
};
use rustc_hash::FxHashSet;

fn register_in_bounds(register: u16, limit: u16, flags: u16) -> bool {
    register & !(REGISTER_MASK | flags) == 0 && register & REGISTER_MASK < limit
}

fn field_base_in_bounds(base: u16, limit: u16, locals: u16) -> bool {
    let base = FieldBase(base);
    base == FieldBase::THIS
        || base.0 == FieldBase::NESTED
        || base.local_index().is_some_and(|local| local < locals)
        || base.register_index().is_some_and(|register| register < limit)
}

fn operand_in_bounds(
    operand: u16,
    registers: u16,
    locals: u16,
    constants: usize,
    fields: usize,
) -> bool {
    let operand = Operand(operand);
    match operand.kind() {
        Some(OperandKind::Register) => register_in_bounds(operand.payload(), registers, 0),
        Some(OperandKind::Constant) => usize::from(operand.payload()) < constants,
        Some(OperandKind::Field) => usize::from(operand.payload()) < fields,
        Some(OperandKind::Local) => operand.payload() < locals,
        None => false,
    }
}

fn is_numeric_index_operand(operand: Operand) -> bool {
    matches!(
        operand.kind(),
        Some(OperandKind::Register | OperandKind::Local)
    )
}

fn numeric_index_operand_in_bounds(operand: u16, bounds: ValidationBounds) -> bool {
    is_numeric_index_operand(Operand(operand))
        && operand_in_bounds(
            operand,
            bounds.registers,
            bounds.locals,
            bounds.constants,
            bounds.field_sites,
        )
}

fn atom_in_bounds(atom: u32, atoms: usize) -> bool {
    (atom as usize) < atoms
}

fn eval_binding_is_valid(
    binding: &super::EvalBinding,
    function: &super::Function,
    functions: &[super::FunctionSlot],
    atoms: usize,
) -> bool {
    let target = match binding.location {
        super::EvalBindingLocation::Local(_) => Some(function),
        super::EvalBindingLocation::Capture { depth, .. } => {
            let mut parent = function.parent;
            for _ in 0..depth {
                parent = parent
                    .and_then(|id| functions.get(id as usize))
                    .and_then(|function| function.parent);
            }
            parent.and_then(|id| functions.get(id as usize).map(|slot| &**slot))
        }
    };
    let slot = match binding.location {
        super::EvalBindingLocation::Local(slot)
        | super::EvalBindingLocation::Capture { slot, .. } => slot,
    };
    atom_in_bounds(binding.atom, atoms)
        && target.is_some_and(|target| {
            slot < target.locals && usize::from(binding.with_depth) <= function.code.len()
        })
}

/// Every name-binding list is sorted with one entry per atom, and each binding names a slot
/// of the function it resolves to.
fn name_bindings_are_valid(
    function: &super::Function,
    functions: &[super::FunctionSlot],
    atoms: usize,
    checked_captured: &mut rustc_hash::FxHashSet<(usize, u16, Option<u32>)>,
) -> bool {
    let bindings = &function.name_bindings;
    if !strictly_ascending(bindings.direct().iter().map(|binding| binding.atom))
        || !strictly_ascending(bindings.hidden().iter().copied())
        || !bindings
            .hidden()
            .iter()
            .all(|atom| atom_in_bounds(*atom, atoms))
        || !bindings
            .direct()
            .iter()
            .all(|binding| eval_binding_is_valid(binding, function, functions, atoms))
    {
        return false;
    }
    bindings.captured_levels().all(|(depth, level)| {
        let key = (
            level as *const super::CapturedNames as usize,
            depth,
            function.parent,
        );
        checked_captured.contains(&key)
            || (strictly_ascending(level.bindings_at(depth).map(|binding| binding.atom))
                && level
                    .bindings_at(depth)
                    .all(|binding| eval_binding_is_valid(&binding, function, functions, atoms))
                && checked_captured.insert(key))
    })
}

fn strictly_ascending(atoms: impl IntoIterator<Item = super::Atom>) -> bool {
    let mut previous = None;
    atoms.into_iter().all(|atom| {
        previous
            .replace(atom)
            .is_none_or(|previous| previous < atom)
    })
}

fn cache_in_bounds(cache: u16, caches: u16) -> bool {
    cache < caches
}

fn register_window_in_bounds(base: u16, count: u32, registers: u16) -> bool {
    u32::from(base)
        .checked_add(count)
        .is_some_and(|end| end <= u32::from(registers))
}

fn promoted_local_layout_is_valid(function: &super::Function, atoms: &super::AtomTable) -> bool {
    let promoted = &function.local_registers;
    if promoted.is_empty() {
        return true;
    }
    let has_dynamic_local_resolution = function
        .code
        .iter()
        .filter_map(|instruction| instruction_at(function, *instruction))
        .chain(function.wide.iter().copied())
        .any(|instruction| {
            instruction.op().traits().has(Traits::BY_NAME_ACCESS) && promoted.iter().any(|entry| {
                function.local_atoms.get(usize::from(entry.local)) == Some(&instruction.imm())
            })
        });
    let makes_closures = function.code.iter().any(|instruction| instruction.op().makes_closure())
        || function.wide.iter().any(|instruction| instruction.op().makes_closure());
    let eligible_function = function.parent.is_some()
        // A suspension saves the frame's registers, so async and generator bodies promote too.
        && !function.derived_constructor
        // An arrow inside an initializer owns its locals (`compile/arrow.rs`).
        && !(function.class_initializer && !function.is_arrow)
        // A rest parameter is promoted where the list binds its names directly
        // (`FunctionCompiler::binds_parameters_directly`), each its own slot; a list binding
        // its names apart promotes its hidden argument slots.
        && function.arguments_own_their_slots(|atom| atoms.get(atom))
        // Promoted parameters leave their slots, which only an aliasing `arguments` reads.
        && (function.arguments_slot.is_none() || !function.arguments_alias_parameters())
        && !function.inherited_with_scope
        && function.binding_sites.is_empty()
        && !has_dynamic_local_resolution
        // A function that makes closures promotes only parameters, under a selective capture
        // layout that captures none of them (checked per entry below): its closures reach
        // its environment's slots alone (`Compiler::promoted_local_plan`'s `parameters_only`).
        && (!makes_closures || function.selective_capture_slots.is_some() && promoted.iter().all(|entry| entry.local < function.params))
        && !function.code.iter().any(|instruction| {
            instruction.op().is_call_with_eval_flags() && instruction.direct_eval()
        })
        && !function.wide.iter().any(|instruction| {
            instruction.op().is_call_with_eval_flags()
                && ImmediateLayout::direct_eval(instruction.imm())
        });
    eligible_function
        && promoted.iter().enumerate().all(|(index, entry)| {
            entry.local < function.locals
                && entry.register == index as u16
                && entry.register < function.registers
                && function
                    .local_atoms
                    .get(usize::from(entry.local))
                    .is_some_and(|atom| {
                        !function.lexical_atoms.contains(atom)
                            && usize::try_from(*atom).is_ok_and(|atom| atom < atoms.len())
                            && &atoms[*atom as usize] != "arguments"
                            // A hidden argument slot is a parameter's own (`arguments_own_their_slots`).
                            && (!atoms[*atom as usize].starts_with('\0')
                                || entry.local < function.params
                                    && atoms[*atom as usize].starts_with(super::HIDDEN_PARAMETER_PREFIX))
                            && entry.local != function.self_binding_slot.unwrap_or(u16::MAX)
                    })
                && function
                    .selective_capture_slots
                    .as_ref()
                    .is_none_or(|slots| slots.binary_search(&entry.local).is_err())
                && (index == 0 || promoted[index - 1].local < entry.local)
        })
}

fn instruction_uses_promoted_local(
    instruction: super::WideInstruction,
    function: &super::Function,
) -> bool {
    instruction
        .addressed_local_slots()
        .any(|slot| function.promoted_register(slot).is_some())
}

#[derive(Clone, Copy)]
struct ValidationBounds {
    registers: u16,
    locals: u16,
    functions: usize,
    constants: usize,
    environment_clones: usize,
    atoms: usize,
    field_sites: usize,
    cache_sites: u16,
    method_sites: usize,
    object_sites: usize,
    regexp_literal_sites: usize,
    literal_templates: usize,
    superinstructions: usize,
    global_lexical: usize,
    code_len: u32,
}

fn field_domains_in_bounds(instruction: super::WideInstruction, bounds: ValidationBounds) -> bool {
    InstructionField::ALL.iter().copied().all(|field| {
        let value = instruction.field_value(field);
        match instruction.op().field_layout(field) {
            FieldLayout::ResultRegister => {
                if let Some(local) = instruction.numeric_local_target() {
                    local < bounds.locals
                } else {
                    register_in_bounds(instruction.result_register(), bounds.registers, 0)
                }
            }
            FieldLayout::Register | FieldLayout::WriteRegister | FieldLayout::ReadWriteRegister => {
                register_in_bounds(value, bounds.registers, 0)
            }
            FieldLayout::RegisterWindowBase => register_window_base_in_bounds(instruction, value, bounds),
            FieldLayout::RegisterCount => true, // The associated window base owns the bounds check.
            FieldLayout::SignedConstant | FieldLayout::StaticOffset => true,
            FieldLayout::WasmPayloadType => crate::staged::wasm_exception::PayloadType::of_code(value).is_some(),
            FieldLayout::OptionalRegister | FieldLayout::OptionalReadRegister => instruction
                .optional_register_b()
                .is_none_or(|register| register_in_bounds(register, bounds.registers, 0)),
            FieldLayout::CacheSiteIndex => cache_in_bounds(value, bounds.cache_sites),
            FieldLayout::FieldLookupCacheSiteIndex => true,
            FieldLayout::BooleanFlag => instruction.boolean_field(field).is_some(),
            FieldLayout::FunctionIndex => usize::from(value) < bounds.functions,
            // A constant window (`MakeConstArray`, `StringCaseIndex`): its count reaches that many
            // pool entries from the instruction's own index. A dense int switch's count is a case
            // count with no constant behind it (`IntCaseIndex`, whose immediate is the minimum).
            FieldLayout::ElementCount => match instruction.op().immediate_role() {
                super::ImmediateRole::ConstantIndex => instruction
                    .constant_index()
                    .checked_add(usize::from(value))
                    .is_some_and(|end| end <= bounds.constants),
                _ => true,
            },
            FieldLayout::Operand => operand_in_bounds(
                value,
                bounds.registers,
                bounds.locals,
                bounds.constants,
                bounds.field_sites,
            ),
            FieldLayout::NumericIndexOperand => numeric_index_operand_in_bounds(value, bounds),
            FieldLayout::BinaryOperator => {
                u32::from(value) <= oxc_ast::ast::BinaryOperator::Instanceof as u32
            }
            FieldLayout::FieldBase => field_base_domain_in_bounds(instruction, bounds),
            FieldLayout::NumericLocalTarget => {
                instruction.numeric_local_store_fields_valid()
                    && instruction
                        .numeric_local_store_target()
                        .is_none_or(|target| {
                            register_in_bounds(target.register, bounds.registers, 0)
                        })
            }
            FieldLayout::Unused
            | FieldLayout::NumericLocalStoreMarker
            | FieldLayout::ConstructArguments
            | FieldLayout::WideIndexChunk => true,
        }
    })
}

/// Whether a WebAssembly immediate names a valid operator, index or field: the roles
/// `immediate_domains_in_bounds` leaves to the WebAssembly front end.
#[cfg(feature = "wasm")]
fn wasm_immediate_in_bounds(instruction: super::WideInstruction) -> bool {
    match instruction.op().immediate_role() {
        super::ImmediateRole::WasmSimdOperator => {
            crate::wasm::simd::SimdOperator::from_selector(instruction.imm()).is_some()
        }
        super::ImmediateRole::WasmAtomicOperator => {
            crate::wasm::atomic::AtomicOperator::from_tag(instruction.imm()).is_some()
        }
        super::ImmediateRole::WasmMemoryLoadOperator => {
            crate::wasm::memory::MemoryLoad::from_tag(instruction.imm()).is_some()
        }
        super::ImmediateRole::WasmMemoryOffset => true,
        super::ImmediateRole::WasmInstanceSlot => true,
        super::ImmediateRole::WasmI32Immediate => true,
        super::ImmediateRole::WasmMemoryStoreOperator => {
            crate::wasm::memory::MemoryStore::from_tag(instruction.imm()).is_some()
        }
        super::ImmediateRole::WasmI64BinaryOperator => {
            crate::wasm::integer::I64BinaryOperator::from_tag(instruction.imm()).is_some()
        }
        super::ImmediateRole::WasmScalarConversionOperator => {
            crate::wasm::conversion::ScalarConversionOperator::from_tag(instruction.imm()).is_some()
        }
        super::ImmediateRole::WasmF32BinaryOperator => {
            crate::wasm::float::F32BinaryOperator::from_tag(instruction.imm()).is_some()
        }
        super::ImmediateRole::WasmF32UnaryOperator => {
            crate::wasm::float::F32UnaryOperator::from_tag(instruction.imm()).is_some()
        }
        super::ImmediateRole::WasmF64BinaryOperator => {
            crate::wasm::float::F64BinaryOperator::from_tag(instruction.imm()).is_some()
        }
        super::ImmediateRole::WasmF64UnaryOperator => {
            crate::wasm::float::F64UnaryOperator::from_tag(instruction.imm()).is_some()
        }
        super::ImmediateRole::WasmI64UnaryOperator => {
            crate::wasm::integer::I64UnaryOperator::from_tag(instruction.imm()).is_some()
        }
        super::ImmediateRole::WasmGcField => crate::wasm::gc::GcField::from_tag(instruction.imm()).is_some(),
        super::ImmediateRole::WasmGcTypeIndex | super::ImmediateRole::WasmExceptionFieldIndex => {
            true
        } // The attached graph owns this index domain.
        super::ImmediateRole::WasmNonNullCheck => {
            crate::wasm::reference::NonNullCheck::from_tag(instruction.imm()).is_some()
        }
        super::ImmediateRole::WasmReferenceTarget => {
            crate::wasm::reference::ReferenceTarget::from_tag(instruction.imm()).is_some()
        }
        super::ImmediateRole::WasmExternalConversion => {
            crate::wasm::reference::ExternalConversion::from_tag(instruction.imm()).is_some()
        }
        super::ImmediateRole::WasmI31Operator => {
            crate::wasm::i31::I31Operator::from_tag(instruction.imm()).is_some()
        }
        super::ImmediateRole::WasmI32UnaryOperator => {
            crate::wasm::integer::I32UnaryOperator::from_tag(instruction.imm()).is_some()
        }
        _ => true,
    }
}

/// Whether a unary operator code names a unary operator, or a test or pattern operation the
/// residual compiler emits in its place.
fn unary_operator_in_bounds(operator: u32) -> bool {
operator <= oxc_ast::ast::UnaryOperator::Void as u32
    || matches!(operator, super::UNARY_TO_STRING_PRIMITIVE | super::UNARY_ADD_OPERAND_STRING)
    || super::typeof_test(operator).is_some()
    || operator == super::UNARY_TYPEOF_INDEX
    || super::array_pattern_test(operator).is_some()
    || operator == super::UNARY_FRESH_ARRAY_PATTERN
}

    fn reads_environment_slot_on_numeric_path(function: &super::FunctionSlot, instruction: super::WideInstruction, captured: &[u16], slot_is_captured: bool) -> bool {
        let op = instruction.op();
        instruction
            .numeric_local_target()
            .is_some_and(|target| captured.binary_search(&target).is_ok())
            || function.dispatch == super::DispatchClass::Numeric
                && ((op.is_relocatable_local_access() && op.traits().has(Traits::LOCAL_SLOT_STORE) && slot_is_captured)
                    || op.is_relocatable_local_access() && !op.traits().has(Traits::LOCAL_SLOT_STORE)
                        && instruction.numeric_local_store_target().is_some()
                        && slot_is_captured)
            || function.dispatch == super::DispatchClass::Numeric
                && op.traits().has(Traits::ELEMENT_ACCESS) && !op.traits().has(Traits::ELEMENT_STORE)
                && [instruction.operand_b(), instruction.operand_c()]
                    .into_iter()
                    .any(|operand| {
                        operand.kind() == Some(OperandKind::Local)
                            && captured.binary_search(&operand.payload()).is_ok()
                    })
    }

    fn validate_capture_instruction(index: usize, function: &super::FunctionSlot, instruction: super::WideInstruction, captured: &[u16]) -> Result<(), String> {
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

fn validate_source_positions(index: usize, function: &super::FunctionSlot, code_len: u32, source_end: Option<usize>) -> Result<(), String> {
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
fn register_window_base_in_bounds(instruction: super::WideInstruction, value: u16, bounds: ValidationBounds) -> bool {
    let window = instruction.register_window();
    (!instruction.op().traits().has(Traits::WASM_ATOMIC_WINDOW)
        || crate::wasm::atomic::AtomicOperator::from_tag(instruction.imm())
            .is_some_and(|operator| window.count == operator.input_count()))
        && (!instruction.op().traits().has(Traits::WASM_EXCEPTION_WINDOW)
            || window.count >= crate::wasm::tag::ExceptionInput::MIN_COUNT)
        && crate::staged::wasm_gc::GcStep::of(instruction.op()).is_none_or(|step| match step {
            crate::staged::wasm_gc::GcStep::StructNew { descriptor, .. } => window.count >= u16::from(descriptor),
            _ => true,
        })
        && register_window_in_bounds(value, u32::from(window.count), bounds.registers)
}

/// Whether the field lookup of a `FieldBase` field names a field site, or a base and an atom with
/// a cache site, in bounds.
fn field_base_domain_in_bounds(instruction: super::WideInstruction, bounds: ValidationBounds) -> bool {
    match instruction.field_lookup() {
        Some(super::FieldLookup::Site(site)) => site < bounds.field_sites,
        Some(super::FieldLookup::Atom {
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

fn immediate_domains_in_bounds(
    instruction: super::WideInstruction,
    bounds: ValidationBounds,
) -> bool {
    match instruction.op().immediate_role() {
        super::ImmediateRole::ConstantIndex => instruction.constant_index() < bounds.constants,
        super::ImmediateRole::EnvironmentCloneIndex => {
            instruction.environment_clone_index() < bounds.environment_clones
        }
        super::ImmediateRole::ClosureFunctionIndex => {
            (instruction.closure_function_index() as usize) < bounds.functions
        }
        super::ImmediateRole::LocalSlot => instruction.local_slot() < usize::from(bounds.locals),
        super::ImmediateRole::GlobalLexicalIndex => (instruction.imm() as usize) < bounds.global_lexical,
        super::ImmediateRole::AtomIndex => atom_in_bounds(instruction.atom_index(), bounds.atoms),
        super::ImmediateRole::BooleanFlag => instruction.boolean_flag().is_some(),
        super::ImmediateRole::ArrayIndex => instruction.array_index() != super::ARRAY_INDEX_SENTINEL,
        super::ImmediateRole::BinaryOperator => {
            instruction.binary_operator() <= oxc_ast::ast::BinaryOperator::Instanceof as u32
        }
        super::ImmediateRole::AdditionOperator => {
            instruction.binary_operator() == oxc_ast::ast::BinaryOperator::Addition as u32
        }
        super::ImmediateRole::MultiplicationOperator => {
            instruction.binary_operator() == oxc_ast::ast::BinaryOperator::Multiplication as u32
        }
        super::ImmediateRole::UnaryOperator => unary_operator_in_bounds(instruction.unary_operator()),
        super::ImmediateRole::FunctionNamePrefix => {
            instruction.function_name_prefix() <= super::FUNCTION_NAME_PREFIX_SETTER
        }
        super::ImmediateRole::PropertyDefinitionMode => instruction.property_definition_mode().is_some(),
        super::ImmediateRole::ArrayLength => instruction.array_length() <= super::MAX_ARRAY_LENGTH,
        super::ImmediateRole::IntCaseMinimum => true,
        super::ImmediateRole::MethodSiteIndex => instruction.method_site_index() < bounds.method_sites,
        super::ImmediateRole::ObjectSiteIndex => instruction.object_site_index() < bounds.object_sites,
        super::ImmediateRole::RegExpLiteralSiteIndex => {
            instruction.regexp_literal_site_index() < bounds.regexp_literal_sites
        }
        super::ImmediateRole::LiteralTemplateIndex => instruction.literal_template_index() < bounds.literal_templates,
        super::ImmediateRole::SuperinstructionIndex => instruction.superinstruction_index() < bounds.superinstructions,
        super::ImmediateRole::JumpTarget => instruction.jump_target() < bounds.code_len,
        // Control-flow validation bounds the entries and checks that each is a jump.
        super::ImmediateRole::BranchTableCases => true,
        super::ImmediateRole::FieldLookup
        | super::ImmediateRole::WasmSignatureIndex
        | super::ImmediateRole::WasmFunctionIndex
        | super::ImmediateRole::LayoutEncoded
        | super::ImmediateRole::TemplateSiteIndex
        | super::ImmediateRole::Unused
        | super::ImmediateRole::WideInstructionIndex => true,
        // Without the WebAssembly frontend no record names a Wasm role: the image's compiler
        // validated them, and this build runs the image's code, not its module bytes.
        #[cfg(feature = "wasm")]
        _ => wasm_immediate_in_bounds(instruction),
        #[cfg(not(feature = "wasm"))]
        _ => true,
    }
}


fn packed_layout_domains_in_bounds(
    instruction: super::WideInstruction,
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
                || window.count == super::SINGLE_ARGUMENT_CALL_ARGUMENT_COUNT)
                && register_window_in_bounds(
                    window.base,
                    u32::from(window.count),
                    bounds.registers,
                )
        }
        ImmediateLayout::ConstructCountAndFlags => match instruction.construct_arguments() {
            super::ConstructArguments::Registers(window) => {
                register_window_in_bounds(window.base, u32::from(window.count), bounds.registers)
            }
            super::ConstructArguments::Array(register) => {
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

fn object_site_instruction_valid(
    instruction: super::WideInstruction,
    object_sites: &[super::ObjectSite],
    registers: u16,
) -> bool {
    match instruction.op() {
        op if op.traits().has(Traits::RETURNING_OBJECT) => object_sites
            .get(instruction.object_site_index())
            .is_some_and(|site| site.atoms.len() == super::INLINE_OBJECT_SITE_ATOMS),
        op if op.traits().has(Traits::RETURNING_OBJECT_LITERAL) => {
            let Some(site) = object_sites.get(instruction.object_site_index()) else {
                return false;
            };
            let window = instruction.register_window();
            let mut atoms = FxHashSet::default();
            // `MakeObject2` holds the two-field literal; any other nonempty width up to the
            // window is this one's.
            (window.count == 1 || usize::from(window.count) > super::INLINE_OBJECT_SITE_ATOMS)
                && site.atoms.len() == usize::from(window.count)
                && site.atoms.iter().all(|atom| atoms.insert(*atom))
                && register_window_in_bounds(window.base, u32::from(window.count), registers)
        }
        _ => true,
    }
}

impl ResidualProgram {
    /// Validate all cross-table references before a VM can observe the program.
    /// `validate`, unless the program is proven valid (`ValidationProof`).
    pub fn validate_unless_proven(&self) -> Result<(), String> {
        if self.validated.holds() {
            return Ok(());
        }
        self.validate()
    }

    #[quench_macros::test_visible]
    pub(crate) fn validate(&self) -> Result<(), String> {
        if let Some(source) = &self.source { source.validate_call_sites()?; }
        // The compiled-source bytes a position may name: those of the kept text, after its
        // wrapper prefix. A program that keeps no text has none to bound them by.
        let source_end = self.source.as_ref().map(|source| source.base as usize + source.text.len());
        if self.functions.is_empty() && self.kind != super::ProgramKind::Wasm {
            return Err("program has no entry function".into());
        }
        // A Wasm module whose functions lower on their first calls validates the records it
        // has: lowering a function only to check it would keep every record it saves.
        let lazy_wasm = self.wasm_lazy.is_some();
        // Validation reads every record, and the cross-function checks read their parents'.
        if !lazy_wasm {
            self.compile_released();
        }
        let selective_capture_scope_unsafe = if lazy_wasm {
            vec![false; self.functions.len()]
        } else {
            selective_capture_scope_unsafe(&self.functions, &self.atoms)
        };
        // Captured name scopes are shared by sibling functions: each is checked once per
        // position in a parent chain.
        let mut checked_captured_names = rustc_hash::FxHashSet::default();
        for (index, function) in self.functions.iter().enumerate() {
            if lazy_wasm && function.record().is_none() {
                continue;
            }
            self.validate_function(index, function, source_end, &selective_capture_scope_unsafe, &mut checked_captured_names)?;
        }
        self.validate_selective_capture_owners()?;
        self.validate_sites(source_end)
    }


    fn validate_function(&self, index: usize, function: &super::FunctionSlot, source_end: Option<usize>, selective_capture_scope_unsafe: &[bool], checked_captured_names: &mut rustc_hash::FxHashSet<(usize, u16, Option<u32>)>) -> Result<(), String> {
        let module_body = (self.kind == super::ProgramKind::Module && index == 0 && function.parent.is_none())
            .then_some(self.module_link_plan.as_ref())
            .flatten()
            .map(|plan| (plan, &self.module_imports[..]));
        let script_root = matches!(self.kind, super::ProgramKind::Script | super::ProgramKind::Eval)
            && index == 0
            && function.parent.is_none();
        let script_root = script_root.then_some(self.kind == super::ProgramKind::Eval);
        self.validate_function_shape(index, function)?;
        self.validate_function_links(index, function)?;
        self.validate_selective_capture(index, function, module_body, script_root, selective_capture_scope_unsafe)?;
        if !promoted_local_layout_is_valid(function, &self.atoms) {
            return Err(format!(
                "function {index} has an invalid promoted-local layout"
            ));
        }
        let plain_local_slots = self.checked_plain_local_slots(index, function)?;
        self.validate_instance_initializer(index, function)?;
        if !name_bindings_are_valid(
            function,
            &self.functions,
            self.atoms.len(),
            checked_captured_names,
        ) {
            return Err(format!("function {index} has invalid name bindings"));
        }
        let code_len = function.code.len() as u32;
        validate_source_positions(index, function, code_len, source_end)?;
        self.validate_binding_sites(index, function, code_len)?;
        if !function.environment_clones.valid(function.locals) {
            return Err(format!(
                "function {index} has invalid environment clone slots"
            ));
        }
        let bounds = self.validation_bounds(function, code_len);
        self.validate_argument_metadata(index, function, code_len)?;
        for packed in &function.code {
            let Some(instruction) = instruction_at(function, *packed) else {
                return Err(format!("function {index} wide instruction is invalid"));
            };
            self.validate_instruction(index, function, instruction, &plain_local_slots, bounds)?;
        }
        self.validate_handlers(index, function, code_len)?;
        Ok(())
    }

    fn validate_instruction(&self, index: usize, function: &super::FunctionSlot, instruction: super::WideInstruction, plain_local_slots: &crate::bitset::BitSet, bounds: ValidationBounds) -> Result<(), String> {
        if instruction.op().is_wide_marker() {
            return Err(format!("function {index} contains nested wide instruction"));
        }
        if instruction_uses_promoted_local(instruction, function) {
            return Err(format!(
                "function {index} accesses a promoted binding through its local slot"
            ));
        }
        if (instruction.op().traits().has(Traits::PLAIN_LOCAL_LOAD)
            || instruction.op().traits().has(Traits::PLAIN_LOCAL_STORE))
            && !plain_local_slots.contains(instruction.local_slot())
        {
            return Err(format!(
                "function {index} has an unproven plain-local operation"
            ));
        }
        if let Some(captured) = &function.selective_capture_slots {
            validate_capture_instruction(index, function, instruction, captured)?;
        }
        if instruction.op().traits().has(Traits::BINARY_RESULT)
            && instruction.numeric_local_target().is_some_and(|slot| {
                function.dispatch != super::DispatchClass::Numeric
                    && !plain_local_slots.contains(usize::from(slot))
            })
        {
            return Err(format!(
                "function {index} has an unproven plain-local binary target"
            ));
        }
        self.validate_instruction_operands(index, function, instruction, bounds)?;
        Ok(())
    }

    fn validate_instruction_operands(&self, index: usize, function: &super::FunctionSlot, instruction: super::WideInstruction, bounds: ValidationBounds) -> Result<(), String> {
        if !instruction.result_flags_valid() {
            return Err(format!("function {index} result flags are invalid"));
        }
        if !instruction.unused_operands_are_zero() {
            return Err(format!(
                "function {index} {:?} has nonzero unused operands",
                instruction.op()
            ));
        }
        if !field_domains_in_bounds(instruction, bounds)
            || !immediate_domains_in_bounds(instruction, bounds)
            || !packed_layout_domains_in_bounds(instruction, bounds)
            || !object_site_instruction_valid(
                instruction,
                &self.object_sites,
                function.registers,
            )
        {
            return Err(format!(
                "function {index} {:?} has an out-of-domain operand",
                instruction.op()
            ));
        }
        if instruction.op().traits().has(Traits::WASM_MEMORY_OFFSET_CONSTANT)
            && !matches!(
                self.constants.get(instruction.constant_index()),
                Some(super::Constant::WasmBits64(_))
            )
        {
            return Err(format!(
                "function {index} has an invalid Wasm memory offset constant"
            ));
        }
        if instruction.op().traits().has(Traits::WASM_SHUFFLE_CONSTANT)
            && !matches!(self.constants.get(instruction.constant_index()), Some(super::Constant::WasmV128(indices)) if crate::wasm::simd::shuffle_indices_valid(indices))
        {
            return Err(format!("function {index} has invalid SIMD shuffle indices"));
        }
        Ok(())
    }

    fn validate_function_shape(&self, index: usize, function: &super::FunctionSlot) -> Result<(), String> {
        if function.code.is_empty() || !super::control_flow::is_bounded(function) {
            return Err(format!("function {index} can fall off its code"));
        }
        if function.registers > REGISTER_MASK {
            return Err(format!("function {index} has too many registers"));
        }
        // A call plan decides how an activation is laid out, so a seeded one is the
        // function's own derivation, as is every other fact an encoding keeps.
        if !function.derived_facts_hold(self) {
            return Err(format!("function {index} carries facts its code does not derive"));
        }
        if function
            .self_binding_slot
            .is_some_and(|slot| slot >= function.locals)
        {
            return Err(format!("function {index} has an invalid self-binding slot"));
        }
        if let Some(slot) = function.self_binding_slot
            && !function.name_bindings.direct().iter().any(|binding| {
                binding.kind == super::LexicalBindingKind::FunctionName
                    && matches!(
                        binding.location,
                        super::EvalBindingLocation::Local(binding_slot)
                            if binding_slot == slot
                    )
            })
        {
            return Err(format!("function {index} has an unbound self-binding slot"));
        }
        if function.is_arrow && (function.constructible || function.is_class_constructor) {
            return Err(format!("function {index} has invalid arrow-function facts"));
        }
        Ok(())
    }

    fn validate_function_links(&self, index: usize, function: &super::FunctionSlot) -> Result<(), String> {
        if function
            .global_var_atoms()
            .iter()
            .any(|atom| !atom_in_bounds(*atom, self.atoms.len()))
        {
            return Err(format!("function {index} has an invalid global var atom"));
        }
        if function
            .environment_atoms
            .iter()
            .any(|atom| !atom_in_bounds(*atom, self.atoms.len()))
        {
            return Err(format!("function {index} has an invalid environment atom"));
        }
        if function
            .parent
            .is_some_and(|p| p as usize >= self.functions.len())
        {
            return Err(format!("function {index} has an invalid parent"));
        }
        Ok(())
    }

    fn validate_selective_capture(&self, index: usize, function: &super::FunctionSlot, module_body: Option<(&super::ModuleLinkPlan, &[super::ModuleImportBinding])>, script_root: Option<bool>, selective_capture_scope_unsafe: &[bool]) -> Result<(), String> {
        if let Some(captured) = &function.selective_capture_slots
            && ((module_body.is_none() && script_root.is_none() && (index == 0 || function.parent.is_none()))
                || captured.iter().any(|slot| *slot >= function.locals)
                || captured.windows(2).any(|pair| pair[0] >= pair[1]))
        {
            return Err(format!(
                "function {index} has an invalid selective capture layout"
            ));
        }
        if function.selective_capture_slots.is_some()
            && (selective_capture_scope_unsafe[index]
                || !selective_capture_layout_is_eligible(function, index, module_body, script_root, &self.atoms))
        {
            return Err(format!(
                "function {index} has an ineligible selective capture layout"
            ));
        }
        Ok(())
    }

    fn checked_plain_local_slots(&self, index: usize, function: &super::FunctionSlot) -> Result<crate::bitset::BitSet, String> {
        // Wasm locals are frame slots by construction: no environment
        // capture, TDZ, or name binding can observe them.
        let plain_local_slots = if self.kind == super::ProgramKind::Wasm {
            crate::bitset::BitSet::from_fn(usize::from(function.locals), |_| true)
        } else {
function.plain_local_slots(&self.superinstructions)
        };
        // The compiler records its plain-local proof (`lower_settled`); it must be the final code's.
        if let Some(recorded) = function.plain_locals.get()
            && recorded[..] != *plain_local_slots.words()
        {
            return Err(format!("function {index} records a plain-local set its code does not prove"));
        }
        Ok(plain_local_slots)
    }

    fn validate_instance_initializer(&self, index: usize, function: &super::FunctionSlot) -> Result<(), String> {
        if let Some(initializer) = function.instance_initializer() {
            let valid = self
                .functions
                .get(initializer as usize)
                .is_some_and(|plan| {
                    function.derived_constructor
                        && initializer as usize != index
                        && plan.parent == function.parent
                        && plan.class_initializer
                        && !plan.constructible
                        && plan.instance_initializer().is_none()
                });
            if !valid {
                return Err(format!(
                    "function {index} has an invalid instance initializer"
                ));
            }
        }
        Ok(())
    }

    fn validate_binding_sites(&self, index: usize, function: &super::FunctionSlot, code_len: u32) -> Result<(), String> {
        if function
            .binding_sites
            .windows(2)
            .any(|pair| pair[0].resume_pc >= pair[1].resume_pc)
            || function.binding_sites.iter().any(|site| {
                site.resume_pc == 0
                    || site.resume_pc > code_len
                    || site
                        .bindings
                        .windows(2)
                        .any(|pair| pair[0].atom >= pair[1].atom)
                    || site.bindings.iter().any(|binding| {
                        !eval_binding_is_valid(
                            binding,
                            function,
                            &self.functions,
                            self.atoms.len(),
                        )
                    })
            })
        {
            return Err(format!(
                "function {index} has invalid binding-site metadata"
            ));
        }

        Ok(())
    }

    fn validation_bounds(&self, function: &super::FunctionSlot, code_len: u32) -> ValidationBounds {
        ValidationBounds {
            registers: function.registers,
            locals: function.locals,
            functions: self.functions.len(),
            constants: self.constants.len(),
            environment_clones: function.environment_clones.len(),
            atoms: self.atoms.len(),
            field_sites: self.field_sites.len(),
            cache_sites: self.cache_sites.get(),
            method_sites: self.method_sites.len(),
            object_sites: self.object_sites.len(),
            regexp_literal_sites: self.regexp_literal_sites.len(),
            literal_templates: self.literal_templates.len(),
            superinstructions: self.superinstructions.len(),
            global_lexical: self.function_get(0).map_or(0, |root| root.global_lexical_atoms().len()),
            code_len,
        }
    }

    fn validate_argument_metadata(&self, index: usize, function: &super::FunctionSlot, code_len: u32) -> Result<(), String> {
        if function
            .arguments_slot
            .is_some_and(|slot| slot >= function.locals)
            || !function.parameter_flags_agree()
        {
            return Err(format!("function {index} has invalid argument metadata"));
        }
        if function.parameter_end_pc > code_len
            || function.parameter_end_pc != 0 && !function.is_generator
        {
            return Err(format!(
                "function {index} has an invalid parameter boundary"
            ));
        }
        if function
            .undefined_register
            .is_some_and(|register| register >= function.registers)
        {
            return Err(format!(
                "function {index} undefined register is out of bounds"
            ));
        }
        Ok(())
    }

    fn validate_handlers(&self, index: usize, function: &super::FunctionSlot, code_len: u32) -> Result<(), String> {
        for handler in &function.handlers {
            if handler.start > handler.end
                || handler.end > code_len
                || handler.target >= code_len
                || handler
                    .return_target
                    .is_some_and(|target| target >= code_len)
                || handler.return_target.is_some() != handler.return_slot.is_some()
            {
                return Err(format!("function {index} has an invalid handler"));
            }
            if handler.slot.is_some_and(|slot| match slot {
                super::ThrownValueSlot::Local(slot) => slot >= function.locals,
                super::ThrownValueSlot::Register(register) => register >= function.registers,
            }) {
                return Err(format!("function {index} handler slot is out of bounds"));
            }
            if handler
                .return_slot
                .is_some_and(|slot| slot >= function.locals)
            {
                return Err(format!(
                    "function {index} handler return slot is out of bounds"
                ));
            }
        }
        Ok(())
    }

    fn validate_sites(&self, source_end: Option<usize>) -> Result<(), String> {
        for site in &self.method_sites {
            if !atom_in_bounds(site.atom, self.atoms.len())
                || !cache_in_bounds(site.cache, self.cache_sites.get())
                || (site.argument_start as usize)
                    .checked_add(site.argument_count as usize)
                    .is_none_or(|end| end > self.method_arguments.len())
                || site.receiver_path.get().is_some_and(|(atom, cache)| {
                    !atom_in_bounds(atom, self.atoms.len())
                        || !cache_in_bounds(cache, self.cache_sites.get())
                })
            {
                return Err("invalid method site".into());
            }
        }
        for site in &self.field_sites {
            if site.source_offsets().into_iter().flatten().any(|offset| source_end.is_some_and(|end| offset as usize > end))
                || !field_base_in_bounds(site.base.0, REGISTER_MASK, 0)
                || !atom_in_bounds(site.first.0, self.atoms.len())
                || !cache_in_bounds(site.first.1, self.cache_sites.get())
                || site.second.is_some_and(|(atom, cache)| {
                    !atom_in_bounds(atom, self.atoms.len())
                        || !cache_in_bounds(cache, self.cache_sites.get())
                })
                || site.sink.is_some_and(|(atom, cache)| {
                    !atom_in_bounds(atom, self.atoms.len())
                        || !cache_in_bounds(cache, self.cache_sites.get())
                })
            {
                return Err("invalid field site".into());
            }
        }
        for site in &self.object_sites {
            if site
                .atoms
                .iter()
                .any(|atom| !atom_in_bounds(*atom, self.atoms.len()))
            {
                return Err("invalid object site".into());
            }
        }
        for template in &self.literal_templates {
            if !self.literal_template_is_valid(template) {
                return Err("invalid literal template".into());
            }
        }
        self.validate_regexp_sites_and_arguments()
    }

    /// The RegExp literal sites and the method argument registers, the last checks of a program.
    fn validate_regexp_sites_and_arguments(&self) -> Result<(), String> {
        for site in &self.regexp_literal_sites {
            if !matches!(
                self.constants.get(site.pattern_constant as usize),
                Some(super::Constant::String(_))
            ) || !matches!(
                self.constants.get(site.flags_constant as usize),
                Some(super::Constant::String(_))
            ) {
                return Err("invalid RegExp literal site".into());
            }
        }
        if self
            .method_arguments
            .iter()
            .any(|register: &Register| *register > REGISTER_MASK)
        {
            return Err("invalid method argument register".into());
        }
        Ok(())
    }

    /// Whether `steps` name only this program's constants and object sites and, run over
    /// a stack, never take more values than it holds and leave exactly one.
    fn literal_template_is_valid(&self, steps: &[super::LiteralStep]) -> bool {
        let mut depth = 0usize;
        for step in steps {
            let (taken, valid) = match *step {
                super::LiteralStep::Constant(index) => {
                    (0, (index as usize) < self.constants.len())
                }
                super::LiteralStep::Int(_) => (0, true),
                super::LiteralStep::Array(count) => (count as usize, true),
                super::LiteralStep::Object(site) => match self.object_sites.get(site as usize) {
                    Some(site) => (site.atoms.len(), true),
                    None => (0, false),
                },
                super::LiteralStep::Json(start) => (0, self.data_literal_text(start).is_some()),
            };
            if !valid || taken > depth {
                return false;
            }
            depth = depth - taken + 1;
        }
        depth == 1
    }

    fn validate_selective_capture_owners(&self) -> Result<(), String> {
        // JavaScript captures are addressed through the function-parent chain.
        // Wasm uses the same opcodes for slots in its separate instance
        // environment, whose layout is validated by the Wasm module loader.
        if self.kind == super::ProgramKind::Wasm {
            return Ok(());
        }
        for (function_id, function) in self.functions.iter().enumerate() {
            for instruction in function
                .code
                .iter()
                .filter_map(|packed| instruction_at(function, *packed))
                .chain(function.wide.iter().copied())
            {
                if !instruction.op().addresses_capture() {
                    continue;
                }
                let mut owner = function_id;
                let depth = usize::from(instruction.capture_depth()) + 1;
                for _ in 0..depth {
                    let Some(parent) = self.functions[owner].parent else {
                        return Err(format!(
                            "function {function_id} captures outside its ancestor chain"
                        ));
                    };
                    owner = parent as usize;
                }
                if usize::from(instruction.capture_slot())
                    >= usize::from(self.functions[owner].locals)
                {
                    return Err(format!(
                        "function {function_id} captures an out-of-range slot in function {owner}"
                    ));
                }
                if let Some(captured) = &self.functions[owner].selective_capture_slots
                    && captured.binary_search(&instruction.capture_slot()).is_err()
                {
                    return Err(format!(
                        "function {function_id} captures a slot omitted by function {owner}'s selective layout"
                    ));
                }
            }
        }
        Ok(())
    }
}

fn selective_capture_scope_unsafe(
    functions: &[super::FunctionSlot],
    atoms: &super::AtomTable,
) -> Vec<bool> {
    let is_with_enter =
        |atom: usize| atom < atoms.len() && &atoms[atom] == super::WITH_ENTER_BINDING;
    let mut inherited_dynamic_scope = vec![false; functions.len()];
    for (id, function) in functions.iter().enumerate() {
        if let Some(parent) = function.parent.map(|parent| parent as usize) {
            inherited_dynamic_scope[id] =
                inherited_dynamic_scope[parent] || !functions[parent].binding_sites.is_empty();
        }
    }
    let mut unsafe_layout = vec![false; functions.len()];
    for (id, function) in functions.iter().enumerate() {
        // Scanned unvalidated: an instruction whose wide index is out of range is skipped, and
        // the whole wide table is read, where `Function::has_dynamic_scope_access` decodes only
        // the code and must not see an unvalidated program.
        let scanned = function
            .code
            .iter()
            .filter_map(|packed| instruction_at(function, *packed))
            .chain(function.wide.iter().copied());
        if !super::dynamic_scope_access_in(function, scanned)
            && !inherited_dynamic_scope[id]
            && !function.contains_with_statement(is_with_enter)
        {
            continue;
        }
        let mut current = Some(id);
        while let Some(owner) = current {
            unsafe_layout[owner] = true;
            current = functions[owner].parent.map(|parent| parent as usize);
        }
    }
    unsafe_layout
}

/// Whether every local the runtime resolves by name lives in the environment: each local atom is a
/// static name, and the locals that need the environment are captured.
fn local_atoms_are_static(function: &super::Function, atoms: &super::AtomTable, captured: &[u16]) -> bool {
    function.local_atoms.len() == usize::from(function.locals)
        && function.local_atoms.iter().enumerate().all(|(slot, atom)| {
            usize::try_from(*atom).is_ok_and(|atom| {
                atom < atoms.len()
                    && (!super::local_name_requires_environment(&atoms[atom])
                        || u16::try_from(slot)
                            .is_ok_and(|slot| captured.binary_search(&slot).is_ok()))
            })
        })
}

/// Whether the activation of a function splits: a module body (`module_body` given: its link plan
/// and imports) splits whether or not it makes closures, keeping its module-scope bindings in the
/// module environment; a Script's or eval's root without dynamic name resolution splits keeping its
/// global declarations in its environment; a nested function splits only around closures.
fn activation_splits(
    function: &super::Function,
    index: usize,
    module_body: Option<(&super::ModuleLinkPlan, &[super::ModuleImportBinding])>,
    script_root: Option<bool>,
    atoms: &super::AtomTable,
    has_closure: bool,
    captured: &[u16],
) -> bool {
    if let Some(eval) = script_root {
        !function.has_dynamic_scope_access()
            && function.binding_sites.is_empty()
            && function.global_declaration_slots(eval).all(|slot| captured.binary_search(&slot).is_ok())
    } else if let Some((plan, imports)) = module_body {
        function
            .module_environment_slots(plan, imports, |atom| {
                usize::try_from(atom).ok().filter(|atom| *atom < atoms.len()).map(|atom| &atoms[atom])
            })
            .all(|slot| captured.binary_search(&slot).is_ok())
    } else {
        index != 0 && function.parent.is_some() && has_closure
    }
}

fn selective_capture_layout_is_eligible(
    function: &super::Function,
    index: usize,
    module_body: Option<(&super::ModuleLinkPlan, &[super::ModuleImportBinding])>,
    script_root: Option<bool>,
    atoms: &super::AtomTable,
) -> bool {
    let has_closure = function
        .code
        .iter()
        .filter_map(|packed| instruction_at(function, *packed))
        .chain(function.wide.iter().copied())
        .any(|instruction| instruction.op().makes_closure());
    let captured = function
        .selective_capture_slots
        .as_deref()
        .unwrap_or_default();
    let local_atoms_are_static = local_atoms_are_static(function, atoms, captured);
    let mapped_parameter_is_captured =
        function.arguments_alias_parameters() && captured.iter().any(|slot| *slot < function.params);
    // A mapped `arguments` object shares the captured parameters, so it lives in the
    // environment with them; a body that keeps no `arguments` binding maps nothing.
    let mapped_arguments_are_captured = !mapped_parameter_is_captured
        || function
            .arguments_slot
            .is_none_or(|slot| captured.binary_search(&slot).is_ok());

    let activation_splits = activation_splits(function, index, module_body, script_root, atoms, has_closure, captured);
    activation_splits
        && !function.is_async
        && !function.is_generator
        && function.construction_is_private()
        // The compiler splits a rest list that binds directly and a list binding its names
        // apart too (`selective_layout_is_safe`).
        && function.arguments_own_their_slots(|atom| atoms.get(atom))
        && local_atoms_are_static
        && mapped_arguments_are_captured
}

#[cfg(test)]
mod tests {
    use crate::bytecode::{AtomTable, DispatchClass, Function, Instr, Op, ResidualProgram};

    #[test]
    fn for_of_pattern_marks_are_validated() {
        // A value-only array pattern sets RequireIteratorResult's flag; the layout declares it.
        let program = crate::Engine::specialize(
            "let t = 0; for (const [k, v] of new Map([[1, 2]])) t += k + v; for (const x of [1]) t += x; for (const [a, ...r] of [[1, 2]]) t += a;",
            "for-of-pattern.js",
        )
        .unwrap();
        assert_eq!(program.validate(), Ok(()));
    }

    #[test]
    fn rest_list_closure_layouts_are_validated() {
        // The compiler splits a rest list that binds directly; the validator accepts what it emits.
        let program = crate::Engine::specialize(
            "function outer() { function log(first, ...rest) { let hidden = rest.length; return () => first + rest[0] + hidden; } return log(1, 2)(); } outer();",
            "rest-layout.js",
        )
        .unwrap();
        // Validation compiles every released function first.
        assert_eq!(program.validate(), Ok(()));
        assert!(program
            .functions
            .iter()
            .any(|function| function.rest && function.selective_capture_slots.is_some()));
    }

    #[test]
    fn async_promoted_locals_are_validated() {
        // An async body promotes its locals as an ordinary one does, awaiting or not: a
        // suspension saves the frame's registers. The validator accepts what the compiler emits, for
        // default and trailing-comma parameter lists too (Test262 async dflt-params-*,
        // params-trailing-comma-*).
        let program = crate::Engine::specialize(
            "async function trailing(a,) { return a; } async function defaults(a, b = a + 1) { let c = b; return c; } \
             const arrow = async (x = 1, y,) => x + y; async function waits(a) { const b = await a; return b; } \
             trailing(1); defaults(1); arrow(2, 3); waits(4);",
            "async-promoted-locals.js",
        )
        .unwrap();
        // Validation compiles every released function first.
        assert_eq!(program.validate(), Ok(()));
        let promoted = |name: &str| {
            program.functions.iter().any(|function| {
                function.is_async
                    && !function.local_registers.is_empty()
                    && function.header().name.is_some_and(|atom| &program.atoms[atom as usize] == name)
            })
        };
        assert!(promoted("trailing"));
        assert!(
            program.functions.iter().any(|function| function.is_async && function.is_arrow && !function.local_registers.is_empty()),
            "a non-suspending async arrow with defaults and a trailing comma promotes its locals"
        );
        assert!(promoted("waits"), "an awaiting body promotes its locals too");
    }

    #[test]
    fn binding_site_domains_are_validated() {
        let program = crate::Engine::specialize(
            "{let value = 1; with ({}) {value; value = 2; typeof value; delete value;}}",
            "binding-sites.js",
        )
        .unwrap();
        assert!(program.validate().is_ok());
        assert!(program.functions[0].binding_sites.len() >= 2);
        for pc in [0, u32::MAX] {
            let mut invalid = program.clone();
            invalid.functions[0].binding_sites[0].resume_pc = pc;
            assert!(invalid.validate().is_err());
        }
        let mut invalid = program.clone();
        invalid.functions[0].binding_sites.reverse();
        assert!(invalid.validate().is_err());
        let mut invalid = program.clone();
        invalid.functions[0].binding_sites[0].bindings[0].atom = u32::MAX;
        assert!(invalid.validate().is_err());
        let mut invalid = program.clone();
        invalid.functions[0].binding_sites[0].bindings[0].location =
            super::super::EvalBindingLocation::Local(u16::MAX);
        assert!(invalid.validate().is_err());
        let mut invalid = program;
        let binding = invalid.functions[0].binding_sites[0].bindings[0];
        invalid.functions[0].binding_sites[0].bindings.push(binding);
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn name_binding_domains_are_validated() {
        use crate::bytecode::EvalBindingLocation;
        let program = crate::Engine::specialize(
            "function outer() { const captured = 1; return function inner() { eval('0'); return captured; }; }",
            "name-bindings.js",
        ).unwrap();
        assert!(program.validate().is_ok());
        let owner = program
            .functions
            .iter()
            .position(|function| function.name_bindings.resolved().len() >= 2)
            .unwrap();
        let with_bindings = |edit: &dyn Fn(&mut Vec<crate::bytecode::EvalBinding>)| {
            let mut invalid = program.clone();
            let mut bindings = invalid.functions[owner].name_bindings.resolved();
            edit(&mut bindings);
            invalid.functions[owner].name_bindings = crate::bytecode::NameBindings::flat(bindings);
            invalid
        };
        assert!(with_bindings(&|_| {}).validate().is_ok());
        for location in [
            EvalBindingLocation::Local(u16::MAX),
            EvalBindingLocation::Capture {
                depth: u16::MAX,
                slot: 0,
            },
            EvalBindingLocation::Capture {
                depth: 0,
                slot: u16::MAX,
            },
        ] {
            assert!(
                with_bindings(&|bindings| bindings[0].location = location)
                    .validate()
                    .is_err()
            );
        }
        assert!(
            with_bindings(&|bindings| bindings.reverse())
                .validate()
                .is_err()
        );
        assert!(
            with_bindings(&|bindings| bindings[1] = bindings[0])
                .validate()
                .is_err()
        );
        assert!(
            with_bindings(&|bindings| bindings[0].atom = u32::MAX)
                .validate()
                .is_err()
        );
    }

    #[test]
    fn environment_clone_domains_are_validated() {
        let program = crate::Engine::specialize(
            "var readers = []; for (let i = 0; i < 2; i++) readers.push(() => i);",
            "clones.js",
        )
        .unwrap();
        assert!(program.validate().is_ok());
        for slots in [vec![u16::MAX], vec![0, 0], vec![1, 0]] {
            let mut invalid = program.clone();
            invalid.functions[0].environment_clones[0].fresh = slots;
            assert!(invalid.validate().is_err());
        }
        let mut invalid = program;
        invalid.functions[0].environment_clones = Default::default();
        assert!(invalid.validate().is_err());
    }

    fn function(code: Vec<Instr>, registers: u16, root: u32) -> Function {
        Function {
            parent: None,
            name: None,
            inferred_name: None,
            is_arrow: false,
            self_binding_slot: None,
            source_span: None,
            params: 0,
            length: 0,
            parameter_end_pc: 0,
            parameter_atoms: vec![].into(),
            rare: None,
            rest: false,
            is_async: false,
            is_generator: false,
            is_class_constructor: false,
            derived_constructor: false,
            constant_fields: Default::default(),
            super_home_atom: None,
            constructible: true,
            class_initializer: false,
            parameter_eval_arguments_error: false,
            unaliased_arguments: false, rest_alias: false,
            prototype_unobservable: false,
            arguments_slot: None,
            simple_parameters: true,
            strict: false,
            locals: 0,
            local_atoms: vec![].into(),
            environment_atoms: vec![].into(),
            selective_capture_slots: None,
            declared_functions: Default::default(),
            declared_captures: Default::default(),
            local_registers: vec![].into(),
            inherited_with_scope: false,
            lexical_atoms: vec![].into(),
            name_bindings: Default::default(),
            binding_sites: vec![].into(),
            source_positions: Default::default(),
            environment_clones: vec![].into(),
            code,
            wide: vec![],
            registers,
            dispatch: DispatchClass::General,
            decoded: Default::default(),
            plain_locals: Default::default(), caches: Default::default(),
            lazy_flags: Default::default(),
            call_plan: Default::default(),
            handlers: vec![].into(),
            register_roots: crate::bytecode::RegisterRoots::new(root != u32::MAX),
            undefined_register: None,
            parameter_registers: None,
            initial_register: Default::default(),
        }
    }

    fn program(function: Function) -> ResidualProgram {
        ResidualProgram {
            specialized: true,
            kind: crate::bytecode::ProgramKind::Script,
            module_requests: Vec::new(),
            module_imports: Vec::new(),
            module_link_plan: None,
            declared_types: None,
            source_name: String::new(),
            source: None,
            atoms: AtomTable::default(),
            constants: vec![].into(),
            functions: vec![function.into()].into(),
            cache_sites: Default::default(),
            method_sites: vec![].into(),
            method_arguments: vec![].into(),
            field_sites: vec![].into(),
            object_sites: vec![].into(),
            regexp_literal_sites: vec![].into(),
            literal_templates: Vec::new().into(),
            superinstructions: vec![].into(), rewrite_ranges: Default::default(),
            replay: None, first_call_scopes: Default::default(),
            encoded_records: None,
            validated: Default::default(),
            undefined_constant: Default::default(),
            load_encoding: Default::default(),
            closure_reads: None,
            wasm_lazy: None,
        }
    }

    #[test]
    fn table_and_operand_references_are_checked_before_execution() {
        for (op, minimum) in [
            (
                Op::WasmExceptionNew,
                crate::wasm::tag::ExceptionInput::MIN_COUNT,
            ),
            (
                Op::WasmStructNewDesc,
                u16::from(crate::wasm::gc::StructConstruction::Described.described()),
            ),
            (
                Op::WasmStructNewDefaultDesc,
                u16::from(crate::wasm::gc::StructConstruction::DefaultDescribed.described()),
            ),
        ] {
            for count in [0, minimum] {
                let constructor = program(
                    function(
                        vec![
                            Instr::new(op, 0, 0, count, 0),
                            Instr::new(Op::Return, 0, 0, 0, 0),
                        ],
                        1,
                        u32::MAX,
                    ));
                assert_eq!(constructor.validate().is_ok(), count != 0);
            }
        }
        for operator in [
            crate::wasm::atomic::AtomicOperator::I32AtomicLoad,
            crate::wasm::atomic::AtomicOperator::I64AtomicStore,
            crate::wasm::atomic::AtomicOperator::I32AtomicRmwAdd,
            crate::wasm::atomic::AtomicOperator::I64AtomicRmw32CmpxchgU,
            crate::wasm::atomic::AtomicOperator::MemoryAtomicNotify,
            crate::wasm::atomic::AtomicOperator::MemoryAtomicWait32,
            crate::wasm::atomic::AtomicOperator::MemoryAtomicWait64,
        ] {
            let expected = operator.input_count();
            for count in [0, expected - 1, expected, expected + 1] {
                let access = program(
                    function(
                        vec![
                            Instr::new(Op::WasmAtomicAccess, 0, 0, count, operator as u32),
                            Instr::new(Op::Return, 0, 0, 0, 0),
                        ],
                        expected + 1,
                        u32::MAX,
                    ));
                assert_eq!(access.validate().is_ok(), count == expected);
            }
        }
        let invalid_atomic = program(
            function(
                vec![
                    Instr::new(Op::WasmAtomicAccess, 0, 0, 2, u32::from(u8::MAX)),
                    Instr::new(Op::Return, 0, 0, 0, 0),
                ],
                4,
                u32::MAX,
            ));
        assert!(invalid_atomic.validate().is_err());
        let invalid_constant = program(
            function(vec![Instr::new(Op::LoadConst, 0, 0, 0, 0)], 1, u32::MAX));
        assert!(invalid_constant.validate().is_err());

        let mut invalid_shuffle = program(
            function(
                vec![
                    Instr::new(Op::WasmSimdShuffle, 0, 0, 0, 0),
                    Instr::new(Op::Return, 0, 0, 0, 0),
                ],
                1,
                u32::MAX,
            ));
        invalid_shuffle
            .constants
            .push(super::super::Constant::WasmV128(
                [u8::MAX; crate::wasm::V128_BYTES],
            ));
        assert!(invalid_shuffle.validate().is_err());
        invalid_shuffle.constants[0] =
            super::super::Constant::WasmV128([0; crate::wasm::V128_BYTES]);
        assert!(invalid_shuffle.validate().is_ok());
        let mut invalid_selector = program(
            function(
                vec![
                    Instr::new(Op::WasmSimd, 0, 0, 0, u32::from(u8::MAX)),
                    Instr::new(Op::Return, 0, 0, 0, 0),
                ],
                1,
                u32::MAX,
            ));
        assert!(invalid_selector.validate().is_err());
        invalid_selector.functions[0].code[0] =
            Instr::new(Op::WasmI31, 0, 0, 0, u32::from(u8::MAX));
        assert!(invalid_selector.validate().is_err());
        invalid_selector.functions[0].code[0] = Instr::new(
            Op::WasmI31,
            0,
            0,
            0,
            crate::wasm::i31::I31Operator::New as u32,
        );
        assert!(invalid_selector.validate().is_ok());
        invalid_selector.functions[0].code[0] =
            Instr::new(Op::WasmRefAsNonNull, 0, 0, 0, u32::from(u8::MAX));
        assert!(invalid_selector.validate().is_err());
        for check in [
            crate::wasm::reference::NonNullCheck::Reference,
            crate::wasm::reference::NonNullCheck::Function,
        ] {
            invalid_selector.functions[0].code[0] =
                Instr::new(Op::WasmRefAsNonNull, 0, 0, 0, check as u32);
            assert!(invalid_selector.validate().is_ok());
        }
        invalid_selector.functions[0].code[0] =
            Instr::new(Op::WasmRefCast, 0, 0, 0, crate::wasm::reference::EXACT);
        assert!(invalid_selector.validate().is_err());
        invalid_selector.functions[0].code[0] = Instr::new(
            Op::WasmRefCast,
            0,
            0,
            0,
            crate::wasm::reference::ReferenceTarget::from_type(wasmparser::RefType::I31REF)
                .unwrap()
                .tag(),
        );
        assert!(invalid_selector.validate().is_ok());
        invalid_selector.functions[0].code[0] = Instr::new(Op::WasmSimd, 0, 0, 0, 0);
        assert!(invalid_selector.validate().is_ok());

        let invalid_field = program(
            function(vec![Instr::new(Op::GetField, 0, 0, 0, 0)], 1, u32::MAX));
        assert!(invalid_field.validate().is_err());

        let invalid_call = program(
            function(
                vec![Instr::new(
                    Op::Call,
                    0,
                    0,
                    0,
                    super::super::ImmediateLayout::call_immediate(1, 1, false, false),
                )],
                1,
                u32::MAX,
            ));
        assert!(invalid_call.validate().is_err());
    }

    #[test]
    fn reachable_control_flow_cannot_fall_off_code() {
        let fallthrough = program(
            function(vec![Instr::new(Op::Nop, 0, 0, 0, 0)], 1, u32::MAX));
        assert!(fallthrough.validate().is_err());

        let branch_fallthrough = program(
            function(vec![Instr::new(Op::JumpFalse, 0, 0, 0, 0)], 1, u32::MAX));
        assert!(branch_fallthrough.validate().is_err());

        let loop_forever = program(
            function(vec![Instr::new(Op::Jump, 0, 0, 0, 0)], 1, u32::MAX));
        assert!(loop_forever.validate().is_ok());
    }
}
