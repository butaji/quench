#[path = "activation_layout.rs"]
mod activation_layout;
use super::control_flow::instruction_at;
use super::{
    FieldBase, FieldLayout, ImmediateLayout, InstructionField, Operand, OperandKind, REGISTER_MASK,
    Register, ResidualProgram, Traits,
};
use rustc_hash::FxHashSet;

/// The length of the adjacent pairs a sortedness check compares.
const ADJACENT_PAIR: usize = 2;

fn register_in_bounds(register: u16, limit: u16, flags: u16) -> bool {
    register & !(REGISTER_MASK | flags) == 0 && register & REGISTER_MASK < limit
}

fn field_base_in_bounds(base: u16, limit: u16, locals: u16) -> bool {
    let base = FieldBase(base);
    base == FieldBase::THIS
        || base.0 == FieldBase::NESTED
        || base.local_index().is_some_and(|local| local < locals)
        || base
            .register_index()
            .is_some_and(|register| register < limit)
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
    let promoted = &function.local_registers; // AUDIT(TOD-2540 #46) open work order (do it, then delete this comment; never delete it unfixed): Check only bounds and shape here; take promotable slots from compile/promotion.rs promotable_local_slots instead of re-deriving them.
    if promoted.is_empty() {
        return true;
    }
    let has_dynamic_local_resolution = resolves_promoted_by_name(function, promoted);
    let makes_closures = any_makes_closure(function);
    promotion_eligible(
        function,
        atoms,
        promoted,
        has_dynamic_local_resolution,
        makes_closures,
    ) && promoted_entries_valid(function, atoms, promoted)
}

/// Whether a by-name access of `function` resolves one of its promoted locals, by its atom.
fn resolves_promoted_by_name(
    function: &super::Function,
    promoted: &[super::LocalRegister],
) -> bool {
    function
        .code
        .iter()
        .filter_map(|instruction| instruction_at(function, *instruction))
        .chain(function.wide.iter().copied())
        .any(|instruction| {
            instruction.op().traits().has(Traits::BY_NAME_ACCESS)
                && promoted.iter().any(|entry| {
                    function.local_atoms.get(usize::from(entry.local)) == Some(&instruction.imm())
                })
        })
}

/// Whether a body makes closures, in its code or its wide instructions. // AUDIT(TOD-2540 #16) open work order (do it, then delete this comment; never delete it unfixed): Delete this and makes_any_closure; read the one lazy Function::makes_closure() flag that locals_use_environment also reads.
fn any_makes_closure(function: &super::Function) -> bool {
    function
        .code
        .iter()
        .any(|instruction| instruction.op().makes_closure())
        || function
            .wide
            .iter()
            .any(|instruction| instruction.op().makes_closure())
}

/// Whether `function`'s locals may be promoted to registers at all: its shape, its by-name and
/// eval uses, and its closures leave its promoted slots alone. // AUDIT(TOD-2540 #46) open work order (do it, then delete this comment; never delete it unfixed): Delete promotion_eligible; the validator reads the promotion pass's eligibility result and checks only its bounds.
fn promotion_eligible(
    function: &super::Function,
    atoms: &super::AtomTable,
    promoted: &[super::LocalRegister],
    has_dynamic_local_resolution: bool,
    makes_closures: bool,
) -> bool {
    function.parent.is_some()
        // A suspension saves the frame's registers, so async and generator bodies promote too.
        && !function.derived_constructor
        // An arrow inside an initializer owns its locals (`compile/arrow.rs`).
        && !(function.class_initializer && !function.is_arrow)
        // A rest parameter is promoted where the list binds its names directly
        // (`FunctionCompiler::binds_parameters_directly`), each its own slot; a list binding
        // its names apart promotes its hidden argument slots.
        && arguments_permit_promotion(function, atoms)
        && !function.inherited_with_scope
        && function.binding_sites.is_empty()
        && !has_dynamic_local_resolution
        // A function that makes closures promotes only parameters, under a selective capture
        // layout that captures none of them (checked per entry below): its closures reach
        // its environment's slots alone (`Compiler::promoted_local_plan`'s `parameters_only`).
        && closures_leave_parameters(function, promoted, makes_closures)
        && !calls_direct_eval(function)
}

/// Whether the `arguments` object of `function` lets its locals promote: a rest parameter is
/// promoted where the list binds its names directly, and promoted parameters leave their slots,
/// which only an aliasing `arguments` reads.
fn arguments_permit_promotion(function: &super::Function, atoms: &super::AtomTable) -> bool {
    function.arguments_own_their_slots(|atom| atoms.get(atom))
        && (function.arguments_slot.is_none() || !function.arguments_alias_parameters())
}

/// Whether a function that makes closures leaves its promoted slots alone: only parameters are
/// promoted, under a selective capture layout that captures none of them.
fn closures_leave_parameters(
    function: &super::Function,
    promoted: &[super::LocalRegister],
    makes_closures: bool,
) -> bool {
    !makes_closures
        || function.selective_capture_slots.is_some()
            && promoted.iter().all(|entry| entry.local < function.params)
}

/// Whether `function` calls `eval` directly, in its code or its wide instructions.
// HAND-WRITTEN [is is_call_with_eval_flags]
// Why: tests the call-with-eval flags and the direct eval flag on each instruction, deciding eval calls by opcode.
// Delete by: an eval flag query on the staged row (staged/operation.rs) answers this, and an edge fact minted at validate replaces the scan.
fn calls_direct_eval(function: &super::Function) -> bool {
    function
        .code
        .iter()
        .any(|instruction| instruction.op().is_call_with_eval_flags() && instruction.direct_eval())
        || function.wide.iter().any(|instruction| {
            instruction.op().is_call_with_eval_flags()
                && ImmediateLayout::direct_eval(instruction.imm())
        })
}

/// Whether each promoted local is a valid entry of `function`, in register order.
fn promoted_entries_valid(
    function: &super::Function,
    atoms: &super::AtomTable,
    promoted: &[super::LocalRegister],
) -> bool {
    promoted
        .iter()
        .enumerate()
        .all(|(index, entry)| promoted_entry_valid(function, atoms, promoted, index, entry))
}

/// Whether the promoted local `entry`, at position `index` of `promoted`, is a valid entry of
/// `function`.
fn promoted_entry_valid(
    function: &super::Function,
    atoms: &super::AtomTable,
    promoted: &[super::LocalRegister],
    index: usize,
    entry: &super::LocalRegister,
) -> bool {
    entry.local < function.locals
        && entry.register == index as u16
        && entry.register < function.registers
        && function
            .local_atoms
            .get(usize::from(entry.local))
            .is_some_and(|atom| promoted_atom_valid(function, atoms, entry, atom))
        && function
            .selective_capture_slots
            .as_ref()
            .is_none_or(|slots| slots.binary_search(&entry.local).is_err())
        && (index == 0 || promoted[index - 1].local < entry.local)
}

/// Whether the atom `atom` names the promoted local `entry` of `function`: not a lexical or the
/// `arguments` name, and a hidden argument slot only for a parameter.
fn promoted_atom_valid(
    function: &super::Function,
    atoms: &super::AtomTable,
    entry: &super::LocalRegister,
    atom: &super::Atom,
) -> bool {
    !function.lexical_atoms.contains(atom)
        && usize::try_from(*atom).is_ok_and(|atom| atom < atoms.len())
        && &atoms[*atom as usize] != "arguments"
        // A hidden argument slot is a parameter's own (`arguments_own_their_slots`).
        && (!atoms[*atom as usize].starts_with('\0')
            || entry.local < function.params
                && atoms[*atom as usize].starts_with(super::HIDDEN_PARAMETER_PREFIX))
        && entry.local != function.self_binding_slot.unwrap_or(u16::MAX)
}

fn instruction_uses_promoted_local(
    instruction: super::WideInstruction,
    function: &super::Function,
) -> bool {
    instruction
        .addressed_local_slots()
        .any(|slot| function.promoted_register(slot).is_some())
}

mod domains;
use domains::*;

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
        if let Some(source) = &self.source {
            source.validate_call_sites()?;
        }
        // The compiled-source bytes a position may name: those of the kept text, after its
        // wrapper prefix. A program that keeps no text has none to bound them by.
        let source_end = self
            .source
            .as_ref()
            .map(|source| source.base as usize + source.text.len());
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
        self.validate_each_function(lazy_wasm, source_end)?;
        self.validate_selective_capture_owners()?;
        self.validate_sites(source_end)
    }

    /// Validates each function's records, lazily lowered Wasm functions only once they are
    /// lowered.
    fn validate_each_function(
        &self,
        lazy_wasm: bool,
        source_end: Option<usize>,
    ) -> Result<(), String> {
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
            self.validate_function(
                index,
                function,
                source_end,
                &selective_capture_scope_unsafe,
                &mut checked_captured_names,
            )?;
        }
        Ok(())
    }

    /// The module link plan and imports of the module body `function` is, and whether it is the
    /// root of a script or eval program (`Some` with whether it is an eval).
    fn module_and_script_roots(
        &self,
        index: usize,
        function: &super::FunctionSlot,
    ) -> (
        Option<(&super::ModuleLinkPlan, &[super::ModuleImportBinding])>,
        Option<bool>,
    ) {
        let module_body =
            (self.kind == super::ProgramKind::Module && index == 0 && function.parent.is_none())
                .then_some(self.module_link_plan.as_ref())
                .flatten()
                .map(|plan| (plan, &self.module_imports[..]));
        let script_root = matches!(
            self.kind,
            super::ProgramKind::Script | super::ProgramKind::Eval
        ) && index == 0
            && function.parent.is_none();
        let script_root = script_root.then_some(self.kind == super::ProgramKind::Eval);
        (module_body, script_root)
    }

    fn validate_function(
        &self,
        index: usize,
        function: &super::FunctionSlot,
        source_end: Option<usize>,
        selective_capture_scope_unsafe: &[bool],
        checked_captured_names: &mut rustc_hash::FxHashSet<(usize, u16, Option<u32>)>,
    ) -> Result<(), String> {
        let (module_body, script_root) = self.module_and_script_roots(index, function);
        self.validate_function_shape(index, function)?;
        self.validate_function_links(index, function)?;
        self.validate_selective_capture(
            index,
            function,
            module_body,
            script_root,
            selective_capture_scope_unsafe,
        )?;
        if !promoted_local_layout_is_valid(function, &self.atoms) {
            return Err(format!(
                "function {index} has an invalid promoted-local layout"
            ));
        }
        let plain_local_slots = self.checked_plain_local_slots(index, function)?;
        self.validate_instance_initializer(index, function)?;
        self.validate_name_bindings(index, function, checked_captured_names)?;
        let code_len = function.code.len() as u32;
        validate_source_positions(index, function, code_len, source_end)?;
        self.validate_binding_sites(index, function, code_len)?;
        let bounds = self.validation_bounds(function, code_len);
        self.validate_argument_metadata(index, function, code_len)?;
        self.validate_instructions(index, function, &plain_local_slots, bounds)?;
        self.validate_handlers(index, function, code_len)?;
        Ok(())
    }

    fn validate_instructions(
        &self,
        index: usize,
        function: &super::FunctionSlot,
        plain_local_slots: &crate::bitset::BitSet,
        bounds: ValidationBounds,
    ) -> Result<(), String> {
        for packed in &function.code {
            let Some(instruction) = instruction_at(function, *packed) else {
                return Err(format!("function {index} wide instruction is invalid"));
            };
            self.validate_instruction(index, function, instruction, plain_local_slots, bounds)?;
        }
        Ok(())
    }

    fn validate_instruction(
        &self,
        index: usize,
        function: &super::FunctionSlot,
        instruction: super::WideInstruction,
        plain_local_slots: &crate::bitset::BitSet,
        bounds: ValidationBounds,
    ) -> Result<(), String> {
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

    fn validate_instruction_operands(
        &self,
        index: usize,
        function: &super::FunctionSlot,
        instruction: super::WideInstruction,
        bounds: ValidationBounds,
    ) -> Result<(), String> {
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
            || !object_site_instruction_valid(instruction, &self.object_sites, function.registers)
        {
            return Err(format!(
                "function {index} {:?} has an out-of-domain operand",
                instruction.op()
            ));
        }
        self.validate_wasm_constants(index, instruction)?;
        Ok(())
    }

    fn validate_function_shape(
        &self,
        index: usize,
        function: &super::FunctionSlot,
    ) -> Result<(), String> {
        if function.code.is_empty() || !super::control_flow::is_bounded(function) {
            return Err(format!("function {index} can fall off its code"));
        }
        if function.registers > REGISTER_MASK {
            return Err(format!("function {index} has too many registers"));
        }
        // A call plan decides how an activation is laid out, so a seeded one is the
        // function's own derivation, as is every other fact an encoding keeps.
        if !function.derived_facts_hold(self) {
            return Err(format!(
                "function {index} carries facts its code does not derive"
            ));
        }
        self.validate_self_binding(index, function)?;
        if function.is_arrow && (function.constructible || function.is_class_constructor) {
            return Err(format!("function {index} has invalid arrow-function facts"));
        }
        Ok(())
    }

    fn validate_function_links(
        &self,
        index: usize,
        function: &super::FunctionSlot,
    ) -> Result<(), String> {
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

    fn validate_selective_capture(
        &self,
        index: usize,
        function: &super::FunctionSlot,
        module_body: Option<(&super::ModuleLinkPlan, &[super::ModuleImportBinding])>,
        script_root: Option<bool>,
        selective_capture_scope_unsafe: &[bool],
    ) -> Result<(), String> {
        self.validate_capture_bounds(index, function, module_body, script_root)?;
        if function.selective_capture_slots.is_some()
            && (selective_capture_scope_unsafe[index]
                || !selective_capture_layout_is_eligible(
                    function,
                    index,
                    module_body,
                    script_root,
                    &self.atoms,
                ))
        {
            return Err(format!(
                "function {index} has an ineligible selective capture layout"
            ));
        }
        Ok(())
    }

    fn checked_plain_local_slots(
        &self,
        index: usize,
        function: &super::FunctionSlot,
    ) -> Result<crate::bitset::BitSet, String> {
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
            return Err(format!(
                "function {index} records a plain-local set its code does not prove"
            ));
        }
        Ok(plain_local_slots)
    }

    fn validate_instance_initializer(
        &self,
        index: usize,
        function: &super::FunctionSlot,
    ) -> Result<(), String> {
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

    fn validate_binding_sites(
        &self,
        index: usize,
        function: &super::FunctionSlot,
        code_len: u32,
    ) -> Result<(), String> {
        if function
            .binding_sites
            .windows(ADJACENT_PAIR)
            .any(|pair| pair[0].resume_pc >= pair[1].resume_pc)
            || function.binding_sites.iter().any(|site| {
                site.resume_pc == 0
                    || site.resume_pc > code_len
                    || site
                        .bindings
                        .windows(ADJACENT_PAIR)
                        .any(|pair| pair[0].atom >= pair[1].atom)
                    || site.bindings.iter().any(|binding| {
                        !eval_binding_is_valid(binding, function, &self.functions, self.atoms.len())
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
            global_lexical: self
                .function_get(0)
                .map_or(0, |root| root.global_lexical_atoms().len()),
            code_len,
        }
    }

    fn validate_argument_metadata(
        &self,
        index: usize,
        function: &super::FunctionSlot,
        code_len: u32,
    ) -> Result<(), String> {
        if !function.environment_clones.valid(function.locals) {
            return Err(format!(
                "function {index} has invalid environment clone slots"
            ));
        }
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

    fn validate_handlers(
        &self,
        index: usize,
        function: &super::FunctionSlot,
        code_len: u32,
    ) -> Result<(), String> {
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

    fn validate_self_binding(
        &self,
        index: usize,
        function: &super::FunctionSlot,
    ) -> Result<(), String> {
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
        Ok(())
    }

    fn validate_capture_bounds(
        &self,
        index: usize,
        function: &super::FunctionSlot,
        module_body: Option<(&super::ModuleLinkPlan, &[super::ModuleImportBinding])>,
        script_root: Option<bool>,
    ) -> Result<(), String> {
        if let Some(captured) = &function.selective_capture_slots
            && ((module_body.is_none()
                && script_root.is_none()
                && (index == 0 || function.parent.is_none()))
                || captured.iter().any(|slot| *slot >= function.locals)
                || captured
                    .windows(ADJACENT_PAIR)
                    .any(|pair| pair[0] >= pair[1]))
        {
            return Err(format!(
                "function {index} has an invalid selective capture layout"
            ));
        }
        Ok(())
    }

    fn validate_wasm_constants(
        &self,
        index: usize,
        instruction: super::WideInstruction,
    ) -> Result<(), String> {
        if instruction
            .op()
            .traits()
            .has(Traits::WASM_MEMORY_OFFSET_CONSTANT)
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

    fn validate_name_bindings(
        &self,
        index: usize,
        function: &super::FunctionSlot,
        checked_captured_names: &mut rustc_hash::FxHashSet<(usize, u16, Option<u32>)>,
    ) -> Result<(), String> {
        if !name_bindings_are_valid(
            function,
            &self.functions,
            self.atoms.len(),
            checked_captured_names,
        ) {
            return Err(format!("function {index} has invalid name bindings"));
        }
        Ok(())
    }

    fn validate_sites(&self, source_end: Option<usize>) -> Result<(), String> {
        self.validate_method_sites()?;
        self.validate_field_sites(source_end)?;
        self.validate_object_and_literal_sites()?;
        self.validate_regexp_sites_and_arguments()
    }

    fn validate_method_sites(&self) -> Result<(), String> {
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
        Ok(())
    }

    fn validate_field_sites(&self, source_end: Option<usize>) -> Result<(), String> {
        for site in &self.field_sites {
            if site
                .source_offsets()
                .into_iter()
                .flatten()
                .any(|offset| source_end.is_some_and(|end| offset as usize > end))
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
        Ok(())
    }

    fn validate_object_and_literal_sites(&self) -> Result<(), String> {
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
        Ok(())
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
                super::LiteralStep::Constant(index) => (0, (index as usize) < self.constants.len()),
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
fn local_atoms_are_static(
    function: &super::Function,
    atoms: &super::AtomTable,
    captured: &[u16],
) -> bool {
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
            && function
                .global_declaration_slots(eval)
                .all(|slot| captured.binary_search(&slot).is_ok())
    } else if let Some((plan, imports)) = module_body {
        function
            .module_environment_slots(plan, imports, |atom| {
                usize::try_from(atom)
                    .ok()
                    .filter(|atom| *atom < atoms.len())
                    .map(|atom| &atoms[atom])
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
    let has_closure = makes_any_closure(function);
    let captured = function
        .selective_capture_slots
        .as_deref()
        .unwrap_or_default();
    let local_atoms_are_static = local_atoms_are_static(function, atoms, captured);
    let mapped_arguments_are_captured = mapped_arguments_are_captured(function, captured);

    let activation_splits = activation_splits(
        function,
        index,
        module_body,
        script_root,
        atoms,
        has_closure,
        captured,
    );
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

/// Whether any instruction of `function`, wide or not, makes a closure. // AUDIT(TOD-2540 #16) open work order (do it, then delete this comment; never delete it unfixed): Delete this twin of any_makes_closure; use the shared lazy Function::makes_closure() instead of rescanning code and wide.
fn makes_any_closure(function: &super::Function) -> bool {
    function
        .code
        .iter()
        .filter_map(|packed| instruction_at(function, *packed))
        .chain(function.wide.iter().copied())
        .any(|instruction| instruction.op().makes_closure())
}

/// A mapped `arguments` object shares the captured parameters, so it lives in the environment
/// with them; a body that keeps no `arguments` binding maps nothing.
fn mapped_arguments_are_captured(function: &super::Function, captured: &[u16]) -> bool {
    let mapped_parameter_is_captured = function.arguments_alias_parameters()
        && captured.iter().any(|slot| *slot < function.params);
    !mapped_parameter_is_captured
        || function
            .arguments_slot
            .is_none_or(|slot| captured.binary_search(&slot).is_ok())
}

#[cfg(test)]
mod tests;
