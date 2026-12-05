//! The frame of one compiled function: its binding layout, its register plan, the prologue and
//! body it emits, and the record that finishes it.

use super::*;

/// The bindings one function declares before its body is emitted, and the slots they take.
pub(super) struct ScopeLayout {
    pub(super) body_lexicals: Vec<(Atom, LexicalBindingKind)>,
    pub(super) lexical_atoms: Vec<Atom>,
    pub(super) rest_alias: Option<String>,
    pub(super) params: Vec<Atom>,
    pub(super) locals: Vec<Atom>,
    pub(super) parameter_local_count: usize,
    pub(super) function_scope: FxHashSet<Atom>,
    pub(super) annex_b_collisions: early::AnnexBCollisions,
    pub(super) root_strict: bool,
    pub(super) module_goal: bool,
    pub(super) capture_script_completion: bool,
    pub(super) name_binding: Option<(Atom, Atom)>,
    pub(super) self_binding_slot: Option<u16>,
    pub(super) declared_functions: Vec<u16>,
    pub(super) parameter_arguments_slot: Option<u16>,
    pub(super) arguments_slot: Option<u16>,
    pub(super) environment_atoms: Vec<Atom>,
    pub(super) arguments: Atom,
}

/// How a function's bodies and parameters promote to registers, and the direct-eval and
/// declaration facts that decide it.
pub(super) struct RegisterPlan {
    pub(super) promoted: PromotedLocalPlan,
    pub(super) dynamic_eval: bool,
    pub(super) binds_dynamically: bool,
    pub(super) simple_parameters: bool,
    pub(super) declared_parameters: Vec<u16>,
}

impl<'a> Compiler<'a> {
    /// The bindings function `id` declares before its body is emitted: its parameters, locals,
    /// `arguments` and self-name binding, with the slots each takes.
    pub(super) fn scope_layout(
        &mut self,
        id: u32,
        parent: Option<u32>,
        options: &FunctionOptions<'_>,
        names: &[String],
        body: &[Statement<'_>],
        unseen: (bool, bool, bool),
    ) -> ScopeLayout {
        let body_lexicals = self.collect_body_lexical_bindings(body);
        let lexical_atoms: Vec<Atom> = body_lexicals.iter().map(|(atom, _)| *atom).collect();
        let rest_alias = rest_alias::rest_alias(options, unseen, body);
        let (params, mut locals) = self.parameter_locals(options, names, rest_alias.is_some());
        let parameter_local_count = locals.len();
        let root_strict = self.root_strict || options.strict;
        let annex_b_collisions = self.annex_b_collisions(body);
        let mut function_scope =
            self.body_scope_locals(parent, body, &mut locals, root_strict, &annex_b_collisions);
        let name_binding =
            self.self_name_binding(options.name_binding, &function_scope, &mut locals, id);
        let self_binding_slot = name_binding.as_ref().and_then(|(_, binding)| {
            locals
                .iter()
                .position(|atom| atom == binding)
                .and_then(|slot| u16::try_from(slot).ok())
        });
        let declared_functions = if parent.is_some() {
            self.declared_function_slots(body, &locals, params.len())
        } else {
            Vec::new()
        };
        let arguments = self.atom("arguments");
        let parameter_shadows_arguments = locals[..parameter_local_count].contains(&arguments);
        let has_arguments_binding = locals.contains(&arguments);
        let parameter_arguments_slot = options
            .defaults
            .filter(|parameters| {
                has_arguments_binding
                    && !parameter_shadows_arguments
                    && !FunctionCompiler::binds_parameters_directly(parameters)
            })
            .map(|_| {
                let slot = locals.len() as u16;
                locals.push(self.atom("\0quench:parameter-arguments"));
                slot
            });
        let module_goal = self.module_goal;
        let capture_script_completion = parent.is_none() && self.capture_script_completion;
        if capture_script_completion && !root_strict {
            function_scope.retain(|atom| lexical_atoms.contains(atom));
        }
        let arguments_slot = arguments_binding_slot(
            &mut locals,
            &mut function_scope,
            arguments,
            parameter_arguments_slot,
            parent.is_none() || options.class_initializer,
            parameter_shadows_arguments,
            has_arguments_binding,
        );
        let environment_atoms = locals
            .iter()
            .copied()
            .filter(|atom| function_scope.contains(atom))
            .collect();
        ScopeLayout {
            body_lexicals,
            lexical_atoms,
            rest_alias,
            params,
            locals,
            parameter_local_count,
            function_scope,
            annex_b_collisions,
            root_strict,
            module_goal,
            capture_script_completion,
            name_binding,
            self_binding_slot,
            declared_functions,
            parameter_arguments_slot,
            arguments_slot,
            environment_atoms,
            arguments,
        }
    }

    /// The parameters' atoms, with the rest alias left out, and the locals they start: each
    /// parameter, then the names its defaults or patterns bind that no parameter repeats.
    fn parameter_locals(
        &mut self,
        options: &FunctionOptions<'_>,
        names: &[String],
        rest_alias: bool,
    ) -> (Vec<Atom>, Vec<Atom>) {
        let params: Vec<Atom> = names[..names.len().saturating_sub(usize::from(rest_alias))]
            .iter()
            .map(|name| self.atom(name))
            .collect();
        let mut locals = params.clone();
        if let Some(formal) = options.defaults {
            for name in FunctionCompiler::parameter_bound_names(formal) {
                let atom = self.atom(&name);
                if !locals.contains(&atom) {
                    locals.push(atom);
                }
            }
        }
        (params, locals)
    }

    /// The function scope of a body's declarations, which join `locals`.
    fn body_scope_locals(
        &mut self,
        parent: Option<u32>,
        body: &[Statement<'_>],
        locals: &mut Vec<Atom>,
        root_strict: bool,
        annex_b_collisions: &early::AnnexBCollisions,
    ) -> FxHashSet<Atom> {
        let mut function_scope = self.collect_locals(
            body,
            locals,
            root_strict,
            parent.is_some(),
            annex_b_collisions,
        );
        // A script's own top-level lexicals are the realm's global lexical bindings, which the root
        // and its nested functions reach by declaration index (`LoadGlobalLexical`,
        // `StoreGlobalLexical`). The root keeps no local slot or environment slot for them, so no
        // closure captures them. `root_lexical_atoms` is empty for a module and for an eval.
        if parent.is_none() && !self.root_lexical_atoms.is_empty() {
            locals.retain(|atom| !self.root_lexical_atoms.contains(atom));
            function_scope.retain(|atom| !self.root_lexical_atoms.contains(atom));
        }
        function_scope
    }

    /// The register plan of the function `layout` declares: its direct-eval facts, its
    /// declared parameter types, and the plain locals it promotes to registers.
    pub(super) fn register_plan(
        &mut self,
        parent: Option<u32>,
        options: &FunctionOptions<'_>,
        layout: &ScopeLayout,
        body: &[Statement<'_>],
        expression_body: Option<&Expression<'_>>,
    ) -> RegisterPlan {
        let direct_eval = early::direct_eval_facts(options.defaults, body, expression_body);
        let dynamic_eval = direct_eval.eval;
        let simple_parameters = !options.rest_override
            && options
                .defaults
                .is_none_or(|formal| !FunctionCompiler::has_non_simple_parameters(formal));
        let direct_parameters = !options.rest_override
            && options
                .defaults
                .is_none_or(FunctionCompiler::binds_parameters_directly);
        // A list binding its names apart through patterns or defaults that reach no parameter
        // scope promotes just its hidden argument slots; its bindings, which open dead zones,
        // stay plain locals for the later promotion that tracks them (`frame_registers`).
        let hidden_parameters = !direct_parameters
            && !options.rest_override
            && options
                .defaults
                .is_some_and(FunctionCompiler::arguments_promotable_apart);
        let promote_plain_locals = promotes_plain_locals(
            parent,
            options,
            direct_parameters,
            hidden_parameters,
            dynamic_eval,
        );
        let promoted = self.promoted_local_plan(
            promote_plain_locals,
            options.async_function || options.generator,
            hidden_parameters.then_some(layout.params.len()),
            Some((layout.root_strict, &layout.params)),
            body,
            expression_body,
            &layout.locals,
            &layout.function_scope,
            &layout.lexical_atoms,
            layout.self_binding_slot,
        );
        let binds_dynamically = direct_eval.binds_dynamically();
        self.dynamic_binding_scopes += u32::from(binds_dynamically);
        let names = self.formal_type_names();
        let declared_parameters = options.defaults.map_or_else(Vec::new, |formals| {
            typescript::declared_parameters(
                formals,
                self.checked_parameters.as_deref(),
                names.as_ref(),
            )
        });
        RegisterPlan {
            promoted,
            dynamic_eval,
            binds_dynamically,
            simple_parameters,
            declared_parameters,
        }
    }

    /// Opens the emitter of function `id` over its layout and plan, with the facts its record
    /// carries from the start (`FunctionCompiler::new`).
    pub(super) fn open_function(
        &mut self,
        id: u32,
        parent: Option<u32>,
        scopes: &capture_scope::ScopeChain,
        options: &FunctionOptions<'_>,
        layout: &mut ScopeLayout,
        plan: &RegisterPlan,
    ) -> FunctionCompiler<'_, 'a> {
        let mut function = FunctionCompiler::new(
            self,
            std::mem::take(&mut layout.locals),
            std::mem::take(&mut layout.function_scope),
            std::mem::take(&mut layout.annex_b_collisions),
            scopes.clone(),
            id,
            (options.super_static, options.super_home),
            options.async_function,
            options.generator,
            layout.parameter_arguments_slot,
            layout.parameter_local_count,
            options.with_depth,
            &plan.promoted.promoted_local_slots,
            &plan.promoted.clobbered_local_slots,
        );
        function
            .code
            .reserve(code_capacity_hint(options.source_span));
        if let Some((name, binding)) = layout.name_binding {
            function.push_function_name_binding(name, binding);
        }
        function.super_home_atom = options.super_home_atom;
        function.declared_key = if parent.is_none() {
            Some(u32::MAX)
        } else {
            options.source_span.map(|span| span.start)
        };
        function.super_call_binds_this = options.derived_constructor
            || (parent.is_none()
                && function
                    .owner
                    .eval_context
                    .is_some_and(|context| context.super_calls));
        function.strict = layout.root_strict;
        function.class_initializer = options.class_initializer;
        if layout.capture_script_completion {
            track_script_completion(&mut function, options.directive_completion);
        }
        function.dynamic_eval = plan.dynamic_eval;
        function
    }
}

impl FunctionCompiler<'_, '_> {
    /// The prologue of the function: its literal singletons, its `arguments` alias, the TDZ
    /// slots of its lexical bindings, its instance fields, parameter bindings and parameter
    /// `arguments` copy. Returns `parameter_end_pc`, where its body starts.
    pub(super) fn emit_prologue(
        &mut self,
        options: &FunctionOptions<'_>,
        layout: &ScopeLayout,
        plan: &RegisterPlan,
        parent: Option<u32>,
        body: &[Statement<'_>],
    ) -> u32 {
        self.literal_singletons = literal_singletons::Owner {
            parent,
            binds_dynamically: plan.binds_dynamically,
            options,
        }
        .declarations(&self.owner.atoms, &layout.params, body);
        if layout.arguments_slot.is_some() && layout.parameter_arguments_slot.is_none() {
            self.arguments_alias = layout
                .rest_alias
                .clone()
                .or_else(|| early::arguments_alias(options.defaults, body));
        }
        let mut lexical_slots: Vec<_> = layout
            .lexical_atoms
            .iter()
            .filter_map(|atom| self.local_slots.get(atom).copied())
            .collect();
        if parent.is_none() && layout.module_goal {
            for statement in body {
                if let Statement::ExportDefaultDeclaration(export) = statement
                    && let Some(binding) =
                        default_export_binding(&export.declaration, self.owner.source)
                    && let Some(slot) = self.local_slots.get(&self.owner.atom(&binding))
                {
                    lexical_slots.push(*slot);
                }
            }
        }
        self.initialize_tdz_slots(lexical_slots);
        if let Some(fields) = options
            .instance_fields
            .filter(|_| !options.derived_constructor)
        {
            // A base class constructor's receiver is its own [[Construct]]'s, fresh; a derived
            // class's fields run in their initializer on the receiver `super()` returned.
            self.emit_instance_fields(
                fields,
                options.instance_private_methods.unwrap_or_default(),
                options.class_constructor,
            );
        }
        if let Some(defaults) = options.defaults {
            self.emit_parameter_bindings(defaults);
        }
        if let Some(slot) = layout.parameter_arguments_slot
            && !layout.lexical_atoms.contains(&layout.arguments)
        {
            let value = self.reg();
            self.emit(LOCAL_LOAD_OP, value, 0, 0, u32::from(slot));
            self.store_atom(layout.arguments, value);
        }
        self.code.len() as u32
    }

    /// The body of the function, emitted after its prologue: its lexical bindings, hoisted
    /// declarations, implicit body and statements, or its expression, then its return.
    pub(super) fn emit_body(
        &mut self,
        options: &FunctionOptions<'_>,
        layout: &ScopeLayout,
        body: &[Statement<'_>],
        expression_body: Option<&Expression<'_>>,
        streamed: Option<statement_stream::StreamedBody>,
    ) {
        self.push_body_lexical_bindings(&layout.body_lexicals);
        self.emit_hoisted(body);
        if let Some(implicit) = options.implicit_body {
            self.emit_implicit_body(implicit);
        }
        match streamed {
            Some(streamed) => {
                if !self.streamed_body(streamed) {
                    self.owner.reject(
                        Span::new(streamed.start, streamed.end),
                        "SyntaxError: a streamed function body does not parse as checked",
                    );
                }
            }
            None => self.function_body_statements(body),
        }
        let result = if let Some(expression) = expression_body {
            self.expression(expression)
        } else {
            self.statement_completion
                .register()
                .unwrap_or_else(|| self.literal(Constant::Undefined))
        };
        self.emit(RETURN_OP, result, 0, 0, 0);
        // Block scopes add locals after the function's own were counted (`FunctionCompiler::new`):
        // a frame's local count is 16-bit, so one more would wrap it to an empty frame.
        if self.locals.len() > usize::from(u16::MAX) {
            self.owner
                .reject(Span::default(), "function exceeds the local-slot limit");
        }
    }

    /// The `arguments` slot the body keeps: one a closure or a direct eval may read, or one an
    /// instruction reads. Any other slot is dropped.
    fn live_arguments_slot(&self, arguments_slot: Option<u16>) -> Option<u16> {
        let captures_locals = self
            .code
            .iter()
            .any(|instruction| instruction.op().traits().has(Traits::MAKES_CLOSURE))
            || self
                .wide
                .iter()
                .any(|instruction| instruction.op().traits().has(Traits::MAKES_CLOSURE));
        let reads_binding = |op: Op| op.traits().has(Traits::FRAME_SLOT_READ);
        arguments_slot.filter(|slot| {
            (captures_locals && self.owner.arrows_reach_arguments(self.function_id, *slot))
                || self.dynamic_eval
                || self.code.iter().any(|instruction| {
                    reads_binding(instruction.op())
                        && instruction.local_slot() == usize::from(*slot)
                })
                || self.wide.iter().any(|instruction| {
                    reads_binding(instruction.op())
                        && instruction.local_slot() == usize::from(*slot)
                })
        })
    }

    /// The atoms of the function's parameters, as its record names them.
    fn parameter_atoms(&mut self, options: &FunctionOptions<'_>) -> Vec<Atom> {
        options.defaults.map_or_else(Vec::new, |formal| {
            FunctionCompiler::parameter_bound_names(formal)
                .iter()
                .map(|name| self.owner.atom(name))
                .collect()
        })
    }

    /// The compiled record of the function, once its body is emitted: its identity and shape,
    /// and the tables its body built (`BcFunction`).
    #[rustfmt::skip]
    pub(super) fn into_record(
        mut self,
        name: Option<&str>,
        parent: Option<u32>,
        options: &FunctionOptions<'_>,
        layout: &mut ScopeLayout,
        plan: &mut RegisterPlan,
        parameter_end_pc: u32,
    ) -> BcFunction {
        let arguments_slot = self.live_arguments_slot(layout.arguments_slot);
        let parameter_atoms = self.parameter_atoms(options);
        trim_slack(&mut self.code);
        let name_bindings = self.name_bindings();
        let undefined_register = self.used_undefined_register();
        let environment_clones = self.per_site_environment_clones();
        let rest = options.rest_override || options.defaults.is_some_and(|value| value.rest.is_some()) != layout.rest_alias.is_some();
        let length = options.defaults.map_or_else(|| layout.params.len().saturating_sub(usize::from(options.rest_override)), Compiler::formal_length) as u16;
        let rare = crate::bytecode::FunctionRare { declared_parameters: std::mem::take(&mut plan.declared_parameters).into(), ..Default::default() }.boxed();
        BcFunction {
            parent, name: name.map(|value| self.owner.atom(value)), inferred_name: None, is_arrow: false,
            self_binding_slot: layout.self_binding_slot, source_span: options.source_span, params: layout.params.len() as u16, length,
            parameter_end_pc: if options.generator { parameter_end_pc } else { 0 },
            parameter_atoms: parameter_atoms.into(), rare, rest,
            is_async: options.async_function, is_generator: options.generator, is_class_constructor: options.class_constructor, derived_constructor: options.derived_constructor,
            // Only a base class constructor's receiver is made by its own [[Construct]].
            constant_fields: if options.class_constructor && !options.derived_constructor { std::mem::take(&mut self.constant_fields).into() } else { Default::default() },
            super_home_atom: options.super_home_atom,
            constructible: !options.non_constructible && !options.async_function && !options.generator,
            prototype_unobservable: options.prototype_unobservable, class_initializer: options.class_initializer,
            parameter_eval_arguments_error: self.parameter_eval_arguments_error,
            unaliased_arguments: plan.promoted.unaliased_arguments,
            // A rest alias's list is no rest list of the function's own (`rest_alias`).
            rest_alias: layout.rest_alias.as_ref().and(arguments_slot).is_some(),
            arguments_slot, simple_parameters: plan.simple_parameters, strict: layout.root_strict,
            locals: self.locals.len() as u16, local_atoms: self.locals.clone().into(),
            environment_atoms: std::mem::take(&mut layout.environment_atoms).into(),
            selective_capture_slots: None,
            declared_functions: crate::heap::ThinBoxSlice::from_slice(&layout.declared_functions),
            declared_captures: Default::default(),
            local_registers: self.promoted_local_layout().into(),
            inherited_with_scope: options.with_depth != 0,
            lexical_atoms: std::mem::take(&mut layout.lexical_atoms).into(),
            name_bindings, binding_sites: self.binding_sites.into(), source_positions: self.source_positions.freeze(),
            environment_clones, code: self.code, wide: self.wide, registers: self.max_reg, dispatch: DispatchClass::General,
            decoded: Default::default(), plain_locals: Default::default(), lazy_flags: Default::default(),
            caches: Default::default(), call_plan: Default::default(), handlers: self.handlers.into(),
            register_roots: Default::default(), undefined_register, parameter_registers: None, initial_register: Default::default(),
        }
    }
}
