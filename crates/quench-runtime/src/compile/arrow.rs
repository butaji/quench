use super::*;
use crate::bytecode::RETURN_OP;

impl Compiler<'_> {
    pub(super) fn compile_arrow_function(
        &mut self,
        value: &oxc_ast::ast::ArrowFunctionExpression<'_>,
        context: &super::replay::ArrowContext,
    ) -> u32 {
        let super::replay::ArrowContext {
            ref scopes,
            parent,
            super_static,
            super_home,
            super_home_atom,
            inherited_strict,
            class_initializer,
            lexical_this_atom,
            super_call_binds_this,
            with_depth,
        } = *context;
        if let Some(id) = self.skip_replayed_child() {
            return id;
        }
        let id = self.functions.reserve();
        let call_only = self
            .prototype_unobservable
            .contains(&SourceOffset(value.span.start));
        let source_span = self.source_span(value.span);
        let body_lexicals = if let oxc_ast::ast::ArrowFunctionBody::FunctionBody(body) = &value.body
        {
            self.collect_body_lexical_bindings(&body.statements)
        } else {
            Vec::new()
        };
        let lexical_atoms: Vec<_> = body_lexicals.iter().map(|(atom, _)| *atom).collect();
        let (param_count, mut locals, parameter_atoms) = self.arrow_parameter_locals(&value.params);
        let parameter_local_count = locals.len();
        let strict = inherited_strict
            || matches!(&value.body, oxc_ast::ast::ArrowFunctionBody::FunctionBody(body) if body.directives.iter().any(|directive| directive.directive == "use strict"));
        let (function_scope, annex_b_collisions) = match &value.body {
            oxc_ast::ast::ArrowFunctionBody::FunctionBody(body) => {
                let collisions = self.annex_b_collisions(&body.statements);
                (
                    self.collect_locals(&body.statements, &mut locals, strict, false, &collisions),
                    collisions,
                )
            }
            _ => (
                locals.iter().copied().collect(),
                early::AnnexBCollisions::default(),
            ),
        };
        let environment_atoms = locals
            .iter()
            .copied()
            .filter(|atom| function_scope.contains(atom))
            .collect();
        let simple_parameters = !FunctionCompiler::has_non_simple_parameters(&value.params);
        let (body_statements, expression_body) = match &value.body {
            oxc_ast::ast::ArrowFunctionBody::FunctionBody(body) => (&body.statements[..], None),
            body => (&[][..], body.as_expression()),
        };
        let direct_eval =
            early::direct_eval_facts(Some(&*value.params), body_statements, expression_body);
        let dynamic_eval = direct_eval.eval;
        // An arrow inside a field initializer or static block (`class_initializer`) still
        // owns its parameters and locals: the initializer's restrictions (no `arguments`) are
        // early errors, and direct eval is excluded below.
        // As a function's (`direct_parameters`): an identifier rest parameter's local is
        // filled with the rest array as the arrow activates, so it promotes as any parameter.
        // A list binding its names apart promotes just its hidden argument slots, as a
        // function's does (`Compiler::compile_function`).
        let direct_parameters = FunctionCompiler::binds_parameters_directly(&value.params);
        let hidden_parameters =
            !direct_parameters && FunctionCompiler::arguments_promotable_apart(&value.params);
        let super::PromotedLocalPlan {
            promoted_local_slots,
            clobbered_local_slots,
            ..
        } = self.promoted_local_plan(
            parent.is_some()
                && (direct_parameters || hidden_parameters)
                && with_depth == 0
                && !dynamic_eval,
            value.r#async,
            hidden_parameters.then_some(value.params.items.len()),
            None,
            body_statements,
            expression_body,
            &locals,
            &function_scope,
            &lexical_atoms,
            None,
        );
        let binds_dynamically = direct_eval.binds_dynamically();
        self.names.dynamic_binding_scopes += u32::from(binds_dynamically);
        let names = self.formal_type_names();
        let declared_parameters = super::typescript::declared_parameters(
            &value.params,
            self.checked_parameters.as_deref(),
            names.as_ref(),
        );
        let mut function = FunctionCompiler::new(
            self,
            locals,
            function_scope,
            annex_b_collisions,
            scopes.clone(),
            id,
            (false, false),
            value.r#async,
            false,
            None,
            parameter_local_count,
            with_depth,
            &promoted_local_slots,
            &clobbered_local_slots,
        );
        function
            .code
            .reserve(super::code_capacity_hint(source_span));
        function.strict = strict;
        function.declared_key = source_span.map(|span| span.start);
        function.super_static = super_static;
        function.super_home = super_home;
        function.super_home_atom = super_home_atom;
        function.class_initializer = class_initializer;
        function.super_call_binds_this = super_call_binds_this;
        function.this_override = lexical_this_atom.map(|atom| function.load_atom(atom));
        function.dynamic_eval = dynamic_eval;
        let lexical_slots = lexical_atoms
            .iter()
            .filter_map(|atom| function.local_slots.get(atom).copied())
            .collect();
        function.initialize_tdz_slots(lexical_slots);
        function.emit_parameter_bindings(&value.params);
        function.push_body_lexical_bindings(&body_lexicals);
        emit_arrow_body(&mut function, &value.body);
        // As in `Compiler::compile_function`: no doubling slack beside the syntax tree.
        super::trim_slack(&mut function.code);
        let name_bindings = function.name_bindings();
        let undefined_register = function.used_undefined_register();
        let environment_clones = function.per_site_environment_clones();
        let result = BcFunction {
            parent,
            name: None,
            inferred_name: None,
            is_arrow: true,
            self_binding_slot: None,
            source_span,
            params: param_count as u16,
            length: value
                .params
                .items
                .iter()
                .take_while(|item| item.initializer.is_none())
                .count() as u16,
            parameter_end_pc: 0,
            parameter_atoms: parameter_atoms.into_iter().collect(),
            rare: crate::bytecode::FunctionRare {
                declared_parameters: declared_parameters.into(),
                ..Default::default()
            }
            .boxed(),
            rest: value.params.rest.is_some(),
            is_async: value.r#async,
            is_generator: false,
            is_class_constructor: false,
            derived_constructor: false,
            constant_fields: Default::default(),
            super_home_atom,
            constructible: false,
            class_initializer,
            parameter_eval_arguments_error: false,
            unaliased_arguments: false,
            rest_alias: false,
            // A call-only arrow (`call_only`) closes as a `Value::known_closure`, with no function object.
            prototype_unobservable: call_only,
            arguments_slot: None,
            simple_parameters,
            strict,
            locals: function.locals.len() as u16,
            local_atoms: function.locals.clone().into(),
            environment_atoms,
            selective_capture_slots: None,
            declared_functions: Default::default(),
            declared_captures: Default::default(),
            local_registers: function.promoted_local_layout().into(),
            inherited_with_scope: with_depth != 0,
            lexical_atoms: lexical_atoms.into(),
            name_bindings,
            binding_sites: function.binding_sites.into(),
            source_positions: function.source_positions.freeze(),
            environment_clones,
            code: function.code,
            wide: function.wide,
            registers: function.max_reg,
            dispatch: DispatchClass::General,
            decoded: Default::default(),
            plain_locals: Default::default(),
            caches: Default::default(),
            lazy_flags: Default::default(),
            call_plan: Default::default(),
            handlers: function.handlers.into(),
            register_roots: Default::default(),
            undefined_register,
            parameter_registers: None,
            initial_register: Default::default(),
        };
        self.functions.set(id, result);
        self.names.dynamic_binding_scopes -= u32::from(binds_dynamically);
        self.record_function_exit(id);
        id
    }

    /// An arrow's parameter count, its locals (its parameters' names, then its other bound names, each
    /// once) and the atoms its bound names take in order (`parameter_atoms`).
    fn arrow_parameter_locals(
        &mut self,
        params: &oxc_ast::ast::FormalParameters<'_>,
    ) -> (usize, Vec<Atom>, Vec<Atom>) {
        let names = FunctionCompiler::params_from_formals(params, self);
        let mut locals: Vec<Atom> = names.iter().map(|name| self.atom(name)).collect();
        let parameter_atoms: Vec<Atom> = FunctionCompiler::parameter_bound_names(params)
            .iter()
            .map(|name| self.atom(name))
            .collect();
        for &atom in &parameter_atoms {
            if !locals.contains(&atom) {
                locals.push(atom);
            }
        }
        (names.len(), locals, parameter_atoms)
    }
}

/// Emits an arrow's body into `function`: its statements then an `undefined` return, or the
/// expression's value returned.
fn emit_arrow_body(
    function: &mut FunctionCompiler<'_, '_>,
    body: &oxc_ast::ast::ArrowFunctionBody<'_>,
) {
    match body {
        oxc_ast::ast::ArrowFunctionBody::FunctionBody(body) => {
            function.emit_hoisted(&body.statements);
            function.function_body_statements(&body.statements);
            let undefined = function.literal(Constant::Undefined);
            function.emit(RETURN_OP, undefined, 0, 0, 0);
        }
        body => {
            let expression = body.as_expression().expect("arrow expression body");
            let result = function.expression(expression);
            function.emit(RETURN_OP, result, 0, 0, 0);
        }
    }
}
