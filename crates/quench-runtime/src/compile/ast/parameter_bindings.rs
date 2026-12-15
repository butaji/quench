//! Function compiler core: parameter bindings.

use super::*;

/// The binary operator code of `===` (`Binary`'s operand selects it).
const STRICT_EQUALITY_OPERATOR: u32 = 2;

impl<'a, 'b> FunctionCompiler<'a, 'b> {
    pub(in crate::compile) fn params_from_formals<'c>(
        params: &'c oxc_ast::ast::FormalParameters<'c>,
        _owner: &mut Compiler<'_>,
    ) -> Vec<String> {
        Self::parameter_local_names(params)
    }

    pub(super) fn parameter_local_names(
        params: &oxc_ast::ast::FormalParameters<'_>,
    ) -> Vec<String> {
        let non_simple = !Self::binds_parameters_directly(params);
        let mut result = params
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| Self::parameter_name(&item.pattern, index, non_simple))
            .collect::<Vec<_>>();
        if let Some(rest) = &params.rest {
            result.push(Self::parameter_name(
                &rest.rest.argument,
                params.items.len(),
                non_simple,
            ));
        }
        result
    }

    /// Whether each parameter's binding is the local its argument arrives in: identifiers
    /// without initializers, and an identifier rest parameter, whose local the activation
    /// fills with the rest array. Such a list evaluates nothing and binds no pattern, so it
    /// needs no parameter-scope bindings; a rest one is still non-simple to the language
    /// (`has_non_simple_parameters`): its `arguments` is unmapped.
    pub(in crate::compile) fn binds_parameters_directly(
        params: &oxc_ast::ast::FormalParameters<'_>,
    ) -> bool {
        params.items.iter().all(|item| {
            item.initializer.is_none()
                && matches!(item.pattern, BindingPattern::BindingIdentifier(_))
        }) && params
            .rest
            .as_ref()
            .is_none_or(|rest| matches!(rest.rest.argument, BindingPattern::BindingIdentifier(_)))
    }

    /// Whether a list binding its names apart (`binds_parameters_directly` fails) keeps each
    /// argument in a hidden slot a register can hold: no rest list, and patterns and defaults
    /// that reach no parameter scope (`early::parameters_reach_no_scope`).
    pub(in crate::compile) fn arguments_promotable_apart(
        params: &oxc_ast::ast::FormalParameters<'_>,
    ) -> bool {
        params.rest.is_none()
            && super::super::early::parameters_reach_no_scope(
                params,
                &Self::parameter_bound_names(params),
            )
    }

    pub(in crate::compile) fn has_non_simple_parameters(
        params: &oxc_ast::ast::FormalParameters<'_>,
    ) -> bool {
        params.rest.is_some()
            || params.items.iter().any(|item| {
                item.initializer.is_some()
                    || !matches!(item.pattern, BindingPattern::BindingIdentifier(_))
            })
    }

    pub(super) fn parameter_name(
        pattern: &BindingPattern<'_>,
        index: usize,
        hidden: bool,
    ) -> String {
        if hidden {
            return format!("{}{index}", crate::bytecode::HIDDEN_PARAMETER_PREFIX);
        }
        match pattern {
            BindingPattern::BindingIdentifier(id) => id.name.to_string(),
            _ => format!("{}{index}", crate::bytecode::HIDDEN_PARAMETER_PREFIX),
        }
    }

    pub(in crate::compile) fn parameter_bound_names(
        params: &oxc_ast::ast::FormalParameters<'_>,
    ) -> Vec<String> {
        let mut names = Vec::new();
        for item in &params.items {
            Self::collect_binding_names(&item.pattern, &mut names);
        }
        if let Some(rest) = &params.rest {
            Self::collect_binding_names(&rest.rest.argument, &mut names);
        }
        names
    }

    pub(super) fn collect_binding_names(pattern: &BindingPattern<'_>, names: &mut Vec<String>) {
        super::super::early::collect_pattern_names(pattern, names);
    }

    pub(in crate::compile) fn anonymous_function_definition(expression: &Expression<'_>) -> bool {
        // TypeScript's type-only wrappers name as parentheses do: `const f = (() => {}) as T`.
        match super::super::binding_time::evaluated(expression) {
            Expression::FunctionExpression(function) => function.id.is_none(),
            Expression::ArrowFunctionExpression(_) => true,
            Expression::ClassExpression(class) => class.id.is_none(),
            _ => false,
        }
    }

    /// SetFunctionName of `value` to `name`. A closure just made into `value` from an
    /// anonymous function definition is instead made with the name (`inferred_name`): no
    /// code runs between its creation and the naming, and the definition always gets this
    /// name, so it is static.
    pub(in crate::compile) fn emit_function_name(&mut self, value: Register, name: Atom) {
        if let Some(made) = self.code.last()
            && made.op() == Op::MakeClosure
            && made.result_register() == value
            && self
                .owner
                .name_made_function(made.closure_function_index(), name)
        {
            return;
        }
        let site = self.owner.cache_site();
        self.emit(
            Op::SetFunctionName,
            value,
            Register::from_raw(0),
            Register::from_raw(site),
            name.raw(),
        );
    }

    /// A fresh local named `name`, or `name` with a `HIDDEN_LOCAL_SUFFIX` and a count when a
    /// local of that name exists (`source_binding_name` drops the suffix again).
    pub(in crate::compile) fn hidden_local(&mut self, name: &str) -> Atom {
        let base = self.owner.atom(name);
        let mut suffix = self
            .bookkeeping
            .hidden_local_suffixes
            .get(&base)
            .copied()
            .unwrap_or(0);
        let mut atom = base;
        while self.regs.local_slots.contains_key(&atom) {
            suffix += 1;
            atom = self.owner.atom(&format!(
                "{name}{}{suffix}",
                crate::bytecode::HIDDEN_LOCAL_SUFFIX
            ));
        }
        self.bookkeeping.hidden_local_suffixes.insert(base, suffix);
        let slot = self.locals.len() as u16;
        Rc::get_mut(&mut self.regs.local_slots)
            .expect("function local scope is uniquely owned")
            .insert(atom, slot);
        self.locals.push(atom);
        self.capture_memo.slot_given(atom);
        atom
    }

    /// A fresh frame temporary for `role` (`FRAME_TEMPORARY_PREFIX`), a `hidden_local` no closure
    /// keeps in the environment.
    pub(in crate::compile) fn frame_temporary(&mut self, role: &str) -> Atom {
        self.hidden_local(&format!(
            "{}{role}",
            crate::bytecode::FRAME_TEMPORARY_PREFIX
        ))
    }

    pub(in crate::compile) fn emit_implicit_super(&mut self) {
        let args = self.load_name("\0quench:derived-args");
        let callee = self.super_constructor();
        let result = self.reg();
        self.emit(
            Op::Construct,
            result,
            callee,
            args,
            crate::bytecode::ImmediateLayout::construct_immediate(1, true, true),
        );
        self.emit(
            Op::InitializeThis,
            result,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        self.emit(
            Op::Return,
            result,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
    }

    pub(super) fn static_key<'c>(key: &'c PropertyKey<'c>) -> Option<&'c str> {
        match key {
            PropertyKey::StaticIdentifier(id) => Some(id.name.as_str()),
            PropertyKey::StringLiteral(value) if super::super::string::is_well_formed(value) => {
                Some(value.value.as_str())
            }
            _ => None,
        }
    }

    /// The default of a parameter that its argument left `undefined`: the initializer's value,
    /// named for an anonymous function bound to an identifier, is stored into `current`.
    fn emit_parameter_default(
        &mut self,
        current: Register,
        initializer: &oxc_ast::ast::Expression<'_>,
        pattern: &BindingPattern<'_>,
    ) {
        let undefined = self.literal(Constant::Undefined);
        let missing = self.emit_binary(
            STRICT_EQUALITY_OPERATOR,
            Operand::register(current),
            Operand::register(undefined),
        );
        let skip = self.emit(
            Op::JumpFalse,
            missing,
            Register::from_raw(0),
            Register::from_raw(0),
            0,
        );
        let previous = self.parameters.context;
        self.parameters.context = true;
        let value = self.expression(initializer);
        self.parameters.context = previous;
        if let BindingPattern::BindingIdentifier(identifier) = pattern
            && Self::anonymous_function_definition(initializer)
        {
            let name = self.owner.atom(identifier.name.as_str());
            self.emit_function_name(value, name);
        }
        self.emit(Op::Move, current, value, Register::from_raw(0), 0);
        self.patch(skip);
    }

    pub(in crate::compile) fn emit_parameter_bindings(
        &mut self,
        params: &oxc_ast::ast::FormalParameters<'_>,
    ) {
        // A list that binds directly names each parameter by the slot its argument (or the
        // rest array) already fills, so there is nothing to initialize.
        if Self::binds_parameters_directly(params) {
            return;
        }
        let parameter_names = Self::parameter_local_names(params);
        for name in Self::parameter_bound_names(params) {
            let atom = self.owner.atom(&name);
            if let Some(slot) = self.regs.local_slots.get(&atom).copied() {
                self.emit(
                    Op::InitializeTdz,
                    Register::from_raw(0),
                    Register::from_raw(0),
                    Register::from_raw(0),
                    u32::from(slot),
                );
            }
        }
        for (index, item) in params.items.iter().enumerate() {
            let atom = self.owner.atom(&parameter_names[index]);
            self.emit_parameter_binding(item, atom);
        }
        if let Some(rest) = &params.rest {
            let atom = self.owner.atom(&Self::parameter_name(
                &rest.rest.argument,
                params.items.len(),
                true,
            ));
            let current = self.load_atom(atom);
            self.bind_pattern(&rest.rest.argument, current);
        }
    }

    /// Binds the formal parameter `item` from the local `atom` its argument arrives in, after
    /// its default value.
    fn emit_parameter_binding(&mut self, item: &oxc_ast::ast::FormalParameter<'_>, atom: Atom) {
        let current = self.load_atom(atom);
        if let Some(initializer) = &item.initializer {
            self.emit_parameter_default(current, initializer, &item.pattern);
        }
        if let BindingPattern::BindingIdentifier(identifier) = &item.pattern {
            let binding = self.owner.atom(identifier.name.as_str());
            self.initialize_atom(binding, current);
        } else {
            self.bind_pattern(&item.pattern, current);
        }
    }
}
