//! The per-function checks of a program: each function's shape, links, captures, initializers, binding
//! sites, bounds, argument metadata, handlers and constants.

use super::*;

impl ResidualProgram {
    pub(super) fn validate_function_shape(
        &self,
        index: usize,
        function: &super::super::FunctionSlot,
    ) -> Result<(), String> {
        if function.code.is_empty() || !super::super::control_flow::is_bounded(function) {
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
        if function.kind.is_arrow()
            && (function.kind.constructible() || function.kind.is_class_constructor())
        {
            return Err(format!("function {index} has invalid arrow-function facts"));
        }
        Ok(())
    }

    pub(super) fn validate_function_links(
        &self,
        index: usize,
        function: &super::super::FunctionSlot,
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

    pub(super) fn validate_selective_capture(
        &self,
        index: usize,
        function: &super::super::FunctionSlot,
        module_body: Option<(
            &super::super::ModuleLinkPlan,
            &[super::super::ModuleImportBinding],
        )>,
        script_root: Option<bool>,
        owners: &std::cell::OnceCell<CaptureOwners>,
    ) -> Result<(), String> {
        self.validate_capture_bounds(index, function, module_body, script_root)?;
        if function.selective_capture_slots.is_some()
            && (owners.get_or_init(|| capture_owners(self)).contains(index)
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

    pub(super) fn checked_plain_local_slots(
        &self,
        index: usize,
        function: &super::super::FunctionSlot,
    ) -> Result<crate::bitset::BitSet, String> {
        // Wasm locals are frame slots by construction: no environment
        // capture, TDZ, or name binding can observe them.
        let plain_local_slots = if self.kind == super::super::ProgramKind::Wasm {
            crate::bitset::BitSet::from_fn(usize::from(function.locals), |_| true)
        } else {
            function.plain_local_slots(&self.superinstructions)
        };
        // The compiler records its plain-local proof (`lower_settled`); it must be the final code's.
        if let Some(recorded) = function.plain_locals.peek()
            && recorded[..] != *plain_local_slots.words()
        {
            return Err(format!(
                "function {index} records a plain-local set its code does not prove"
            ));
        }
        Ok(plain_local_slots)
    }

    pub(super) fn validate_instance_initializer(
        &self,
        index: usize,
        function: &super::super::FunctionSlot,
    ) -> Result<(), String> {
        if let Some(initializer) = function.instance_initializer() {
            let valid = self
                .functions
                .get(initializer as usize)
                .is_some_and(|plan| {
                    function.kind.derived()
                        && initializer as usize != index
                        && plan.parent == function.parent
                        && plan.kind.class_initializer()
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

    pub(super) fn validate_binding_sites(
        &self,
        index: usize,
        function: &super::super::FunctionSlot,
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

    pub(super) fn validation_bounds(
        &self,
        function: &super::super::FunctionSlot,
        code_len: u32,
    ) -> ValidationBounds {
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

    pub(super) fn validate_argument_metadata(
        &self,
        index: usize,
        function: &super::super::FunctionSlot,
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
            || function.parameter_end_pc != 0 && !function.kind.is_generator()
        {
            return Err(format!(
                "function {index} has an invalid parameter boundary"
            ));
        }
        if function
            .undefined_register
            .is_some_and(|register| register.raw() >= function.registers)
        {
            return Err(format!(
                "function {index} undefined register is out of bounds"
            ));
        }
        Ok(())
    }

    pub(super) fn validate_handlers(
        &self,
        index: usize,
        function: &super::super::FunctionSlot,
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
                super::super::ThrownValueSlot::Local(slot) => slot >= function.locals,
                super::super::ThrownValueSlot::Register(register) => {
                    register.raw() >= function.registers
                }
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

    pub(super) fn validate_self_binding(
        &self,
        index: usize,
        function: &super::super::FunctionSlot,
    ) -> Result<(), String> {
        if function
            .self_binding_slot
            .is_some_and(|slot| slot >= function.locals)
        {
            return Err(format!("function {index} has an invalid self-binding slot"));
        }
        if let Some(slot) = function.self_binding_slot
            && !function.name_bindings.direct().iter().any(|binding| {
                binding.kind == super::super::LexicalBindingKind::FunctionName
                    && matches!(
                        binding.location,
                        super::super::EvalBindingLocation::Local(binding_slot)
                            if binding_slot == slot
                    )
            })
        {
            return Err(format!("function {index} has an unbound self-binding slot"));
        }
        Ok(())
    }

    pub(super) fn validate_capture_bounds(
        &self,
        index: usize,
        function: &super::super::FunctionSlot,
        module_body: Option<(
            &super::super::ModuleLinkPlan,
            &[super::super::ModuleImportBinding],
        )>,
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

    pub(super) fn validate_wasm_constants(
        &self,
        index: usize,
        instruction: super::super::WideInstruction,
    ) -> Result<(), String> {
        if instruction
            .op()
            .traits()
            .has(Traits::WASM_MEMORY_OFFSET_CONSTANT)
            && !matches!(
                self.constants.get(instruction.constant_index()),
                Some(super::super::Constant::WasmBits64(_))
            )
        {
            return Err(format!(
                "function {index} has an invalid Wasm memory offset constant"
            ));
        }
        if instruction.op().traits().has(Traits::WASM_SHUFFLE_CONSTANT)
            && !matches!(self.constants.get(instruction.constant_index()), Some(super::super::Constant::WasmV128(indices)) if crate::wasm::simd::shuffle_indices_valid(indices))
        {
            return Err(format!("function {index} has invalid SIMD shuffle indices"));
        }
        Ok(())
    }

    pub(super) fn validate_name_bindings(
        &self,
        index: usize,
        function: &super::super::FunctionSlot,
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
}
