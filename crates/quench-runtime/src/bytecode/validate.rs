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

mod domains;
use domains::*;

mod promotion;
use promotion::*;

mod captures;
use captures::*;

mod function_checks;
mod sites;

/// The functions whose parent chain holds a binding site, so their scope is dynamic too.
fn inherited_dynamic_scope(functions: &[super::FunctionSlot]) -> crate::bitset::BitSet {
    let mut inherited = crate::bitset::BitSet::new(functions.len());
    for (id, function) in functions.iter().enumerate() {
        if let Some(parent) = function.parent.map(|parent| parent as usize) {
            let dynamic = inherited.contains(parent) || !functions[parent].binding_sites.is_empty();
            if dynamic {
                inherited.insert(id);
            }
        }
    }
    inherited
}

fn selective_capture_scope_unsafe(
    functions: &[super::FunctionSlot],
    atoms: &super::AtomTable,
) -> crate::bitset::BitSet {
    let is_with_enter =
        |atom: usize| atom < atoms.len() && &atoms[atom] == super::WITH_ENTER_BINDING;
    let inherited_dynamic_scope = inherited_dynamic_scope(functions);
    let mut unsafe_layout = crate::bitset::BitSet::new(functions.len());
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
            && !inherited_dynamic_scope.contains(id)
            && !function.contains_with_statement(is_with_enter)
        {
            continue;
        }
        let mut current = Some(id);
        while let Some(owner) = current {
            unsafe_layout.insert(owner);
            current = functions[owner].parent.map(|parent| parent as usize);
        }
    }
    unsafe_layout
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
            crate::bitset::BitSet::new(self.functions.len())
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
        selective_capture_scope_unsafe: &crate::bitset::BitSet,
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
}

#[cfg(test)]
mod tests;
