//! Emitting a compiled function: opening its compiler, its prologue and its body.
use super::*;

/// Opens the function's compiler over its laid-out frame, binds its own name and sets what its code
/// compiles under (`configure_function`).
pub(in crate::compile) fn open_function<'c, 'a>(
    owner: &'c mut Compiler<'a>,
    source: &FunctionSource<'_, '_, '_>,
    layout: FunctionLocals,
    plan: &FunctionPlan,
    scopes: &capture_scope::ScopeChain,
) -> FunctionCompiler<'c, 'a> {
    let options = source.options;
    let mut function = FunctionCompiler::new(
        owner,
        FunctionFrame {
            locals: layout.locals,
            function_scope: layout.function_scope,
            annex_b_collisions: layout.annex_b_collisions,
            scopes: scopes.clone(),
            function_id: source.id,
            super_flags: (options.super_static, options.super_home),
            kind: options.kind,
            parameter_arguments_slot: plan.arguments.parameter_slot,
            parameter_local_count: layout.parameter_local_count,
            with_depth: options.with_depth,
            promoted_local_slots: &plan.parameters.promotion.promoted_local_slots,
            clobbered_local_slots: &plan.parameters.promotion.clobbered_local_slots,
        },
    );
    function
        .code
        .reserve(code_capacity_hint(options.source_span));
    if let Some((name, binding)) = plan.names.binding {
        function.push_function_name_binding(name, binding);
    }
    configure_function(&mut function, source, plan);
    function
}

/// Sets what the function's code compiles under: its home object, its key, how `super()` binds
/// `this`, its strictness, its completion value, its literal singletons and its `arguments` alias.
fn configure_function(
    function: &mut FunctionCompiler<'_, '_>,
    source: &FunctionSource<'_, '_, '_>,
    plan: &FunctionPlan,
) {
    let options = source.options;
    function.supers.home_atom = options.super_home_atom;
    function.bookkeeping.declared_key = if source.parent.is_none() {
        Some(u32::MAX)
    } else {
        options.source_span.map(|span| span.start)
    };
    function.supers.call_binds_this = options.kind.derived()
        || (source.parent.is_none()
            && function
                .owner
                .eval_context
                .is_some_and(|context| context.super_calls));
    function.strict = plan.body.strict;
    if plan.capture_script_completion {
        track_script_completion(function, options.directive_completion);
    }
    function.modes.dynamic_eval = plan.parameters.direct_eval.eval;
    function.literal_singletons = literal_singletons::Owner {
        parent: source.parent,
        binds_dynamically: plan.parameters.direct_eval.binds_dynamically(),
        options,
    }
    .declarations(&function.owner.atoms, &plan.params, source.body);
    if plan.arguments.slot.is_some() && plan.arguments.parameter_slot.is_none() {
        function.modes.arguments_alias = plan
            .body
            .rest_alias
            .clone()
            .or_else(|| early::arguments_alias(options.defaults, source.body));
    }
}

/// Opens the dead zones of the body's lexical bindings, a module's default-exported declaration's
/// included.
fn initialize_body_tdz(
    function: &mut FunctionCompiler<'_, '_>,
    source: &FunctionSource<'_, '_, '_>,
    lexical_atoms: &[Atom],
) {
    let mut lexical_slots: Vec<_> = lexical_atoms
        .iter()
        .filter_map(|atom| function.regs.local_slots.get(atom).copied())
        .collect();
    if source.parent.is_none() && function.owner.script.module_goal {
        let module_source = function.owner.source;
        for statement in source.body {
            if let Statement::ExportDefaultDeclaration(export) = statement
                && let Some(binding) = default_export_binding(&export.declaration, module_source)
                && let Some(slot) = function
                    .regs
                    .local_slots
                    .get(&function.owner.atom(&binding))
            {
                lexical_slots.push(*slot);
            }
        }
    }
    function.initialize_tdz_slots(lexical_slots);
}

/// Emits the function's prologue: its dead zones, instance fields and parameter bindings; the pc
/// where its parameters end.
pub(in crate::compile) fn emit_prologue(
    function: &mut FunctionCompiler<'_, '_>,
    source: &FunctionSource<'_, '_, '_>,
    plan: &FunctionPlan,
) -> u32 {
    let options = source.options;
    initialize_body_tdz(function, source, &plan.body.atoms);
    if let Some(fields) = options.instance_fields.filter(|_| !options.kind.derived()) {
        // A base class constructor's receiver is its own [[Construct]]'s, fresh; a derived
        // class's fields run in their initializer on the receiver `super()` returned.
        function.emit_instance_fields(
            fields,
            options.instance_private_methods.unwrap_or_default(),
            options.kind.is_class_constructor(),
        );
    }
    if let Some(defaults) = options.defaults {
        function.emit_parameter_bindings(defaults);
    }
    let arguments = plan.arguments.atom;
    if let Some(slot) = plan.arguments.parameter_slot
        && !plan.body.atoms.contains(&arguments)
    {
        let value = function.reg();
        function.emit(
            LOCAL_LOAD_OP,
            value,
            Register::from_raw(0),
            Register::from_raw(0),
            u32::from(slot),
        );
        function.store_atom(arguments, value);
    }
    function.code.len() as u32
}

/// Emits the statements of the function's body: a streamed body's as they were checked, else its
/// statements from the source.
fn emit_body_statements(
    function: &mut FunctionCompiler<'_, '_>,
    source: &FunctionSource<'_, '_, '_>,
    streamed: Option<statement_stream::StreamedBody>,
) {
    match streamed {
        Some(streamed) => {
            if !function.streamed_body(streamed) {
                function.owner.reject(
                    Span::new(streamed.start, streamed.end),
                    "SyntaxError: a streamed function body does not parse as checked",
                );
            }
        }
        None => function.function_body_statements(source.body),
    }
}

/// Emits the function's body, from its hoisted declarations to its return.
pub(in crate::compile) fn emit_function_body(
    function: &mut FunctionCompiler<'_, '_>,
    source: &FunctionSource<'_, '_, '_>,
    plan: &FunctionPlan,
    streamed: Option<statement_stream::StreamedBody>,
) {
    function.push_body_lexical_bindings(&plan.body.lexicals);
    function.emit_hoisted(source.body);
    if let Some(body) = source.options.implicit_body {
        function.emit_implicit_body(body);
    }
    emit_body_statements(function, source, streamed);
    let result = if let Some(expression) = source.expression_body {
        function.expression(expression)
    } else {
        function
            .statement_completion
            .register()
            .unwrap_or_else(|| function.literal(Constant::Undefined))
    };
    function.emit(
        RETURN_OP,
        result,
        Register::from_raw(0),
        Register::from_raw(0),
        0,
    );
    // Block scopes add locals after the function's own were counted (`FunctionCompiler::new`):
    // a frame's local count is 16-bit, so one more would wrap it to an empty frame.
    if function.locals.len() > usize::from(u16::MAX) {
        function
            .owner
            .reject(Span::default(), "function exceeds the local-slot limit");
    }
}
