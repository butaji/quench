use super::*;
use crate::bitset::BitSet;
use crate::bytecode::{Body, Enclosure, FunctionKind, RETURN_OP};

/// An arrow's locals and the scope facts its body compiles against (`Compiler::arrow_locals`).
struct ArrowLocals {
    strict: bool,
    param_count: usize,
    parameter_atoms: Vec<Atom>,
    parameter_local_count: usize,
    locals: Vec<Atom>,
    function_scope: BitSet,
    annex_b_collisions: early::AnnexBCollisions,
    body_lexicals: Vec<(Atom, LexicalBindingKind)>,
    lexical_atoms: Vec<Atom>,
    environment_atoms: Vec<Atom>,
}

/// The decisions an arrow's body is compiled under, besides its locals.
struct ArrowPlan {
    promoted: PromotedLocalPlan,
    dynamic_eval: bool,
    binds_dynamically: bool,
    declared_parameters: Vec<u16>,
}

impl Compiler<'_> {
    pub(super) fn compile_arrow_function(
        &mut self,
        value: &oxc_ast::ast::ArrowFunctionExpression<'_>,
        context: &super::replay::ArrowContext,
    ) -> u32 {
        if let Some(id) = self.skip_replayed_child() {
            return id;
        }
        let id = self.functions.reserve();
        let call_only = self.prototype_unobservable.contains(value.span.start);
        let source_span = self.source_span(value.span);
        let locals = self.arrow_locals(value, context.inherited_strict);
        let plan = self.arrow_plan(value, &locals, context);
        let binds_dynamically = plan.binds_dynamically;
        self.names.dynamic_binding_scopes += u32::from(binds_dynamically);
        let record = self.build_arrow(id, value, context, locals, plan, (source_span, call_only));
        self.functions.set(id, record);
        self.names.dynamic_binding_scopes -= u32::from(binds_dynamically);
        self.record_function_exit(id);
        id
    }

    /// The locals an arrow's parameters and body bind, with its lexical and annex B facts.
    fn arrow_locals(
        &mut self,
        value: &oxc_ast::ast::ArrowFunctionExpression<'_>,
        inherited_strict: bool,
    ) -> ArrowLocals {
        let body_lexicals = match &value.body {
            oxc_ast::ast::ArrowFunctionBody::FunctionBody(body) => {
                self.collect_body_lexical_bindings(&body.statements)
            }
            _ => Vec::new(),
        };
        let lexical_atoms: Vec<_> = body_lexicals.iter().map(|(atom, _)| *atom).collect();
        let (param_count, mut locals, parameter_atoms) = self.arrow_parameter_locals(&value.params);
        let parameter_local_count = locals.len();
        let strict = inherited_strict || has_use_strict(&value.body);
        let (function_scope, annex_b_collisions) = self.arrow_scope(value, &mut locals, strict);
        let environment_atoms = locals
            .iter()
            .copied()
            .filter(|atom| function_scope.contains(atom.index()))
            .collect();
        ArrowLocals {
            strict,
            param_count,
            parameter_atoms,
            parameter_local_count,
            locals,
            function_scope,
            annex_b_collisions,
            body_lexicals,
            lexical_atoms,
            environment_atoms,
        }
    }

    /// The function scope an arrow's block body declares, with its annex B collisions. An
    /// expression body declares only its parameters' locals.
    fn arrow_scope(
        &mut self,
        value: &oxc_ast::ast::ArrowFunctionExpression<'_>,
        locals: &mut Vec<Atom>,
        strict: bool,
    ) -> (BitSet, early::AnnexBCollisions) {
        match &value.body {
            oxc_ast::ast::ArrowFunctionBody::FunctionBody(body) => {
                let collisions = self.annex_b_collisions(&body.statements);
                let scope =
                    self.collect_locals(&body.statements, locals, strict, false, &collisions);
                (scope, collisions)
            }
            _ => (
                atom_set(locals.iter().copied()),
                early::AnnexBCollisions::default(),
            ),
        }
    }

    /// The promotion, eval and declared-type decisions of an arrow.
    fn arrow_plan(
        &mut self,
        value: &oxc_ast::ast::ArrowFunctionExpression<'_>,
        locals: &ArrowLocals,
        context: &super::replay::ArrowContext,
    ) -> ArrowPlan {
        let (body, expression) = arrow_body_parts(&value.body);
        let direct_eval = early::direct_eval_facts(Some(&*value.params), body, expression);
        let dynamic_eval = direct_eval.eval;
        // As a function's (`direct_parameters`): an identifier rest parameter's local is
        // filled with the rest array as the arrow activates, so it promotes as any parameter.
        // A list binding its names apart promotes just its hidden argument slots, as a
        // function's does (`Compiler::compile_function`).
        let direct_parameters = FunctionCompiler::binds_parameters_directly(&value.params);
        let hidden_parameters =
            !direct_parameters && FunctionCompiler::arguments_promotable_apart(&value.params);
        let promoted = self.promoted_local_plan(
            context.parent.is_some()
                && (direct_parameters || hidden_parameters)
                && context.with_depth == 0
                && !dynamic_eval,
            value.r#async,
            hidden_parameters.then_some(value.params.items.len()),
            None,
            body,
            expression,
            &locals.locals,
            &locals.function_scope,
            &locals.lexical_atoms,
            None,
        );
        ArrowPlan {
            promoted,
            dynamic_eval,
            binds_dynamically: direct_eval.binds_dynamically(),
            declared_parameters: self.arrow_declared_parameters(value),
        }
    }

    fn arrow_declared_parameters(
        &mut self,
        value: &oxc_ast::ast::ArrowFunctionExpression<'_>,
    ) -> Vec<u16> {
        let names = self.formal_type_names();
        super::typescript::declared_parameters(
            &value.params,
            self.checked_parameters.as_deref(),
            names.as_ref(),
        )
    }

    /// Compiles an arrow's body into its record: its parameters, lexical bindings and body.
    /// Compiles an arrow's body into its record: its parameters, lexical bindings and body.
    fn build_arrow(
        &mut self,
        id: u32,
        value: &oxc_ast::ast::ArrowFunctionExpression<'_>,
        context: &super::replay::ArrowContext,
        mut locals: ArrowLocals,
        plan: ArrowPlan,
        (source_span, call_only): (Option<crate::bytecode::SourceSpan>, bool),
    ) -> BcFunction {
        let ArrowPlan {
            promoted,
            dynamic_eval,
            declared_parameters,
            ..
        } = plan;
        let mut function = arrow_compiler(self, id, value, context, &mut locals, &promoted);
        configure_arrow(&mut function, context, &locals, source_span, dynamic_eval);
        emit_arrow_contents(&mut function, value, &locals);
        let shape = arrow_shape(
            context,
            value,
            (source_span, call_only),
            locals,
            declared_parameters,
        );
        arrow_record(function, shape)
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

/// What an arrow's record takes from its syntax and its context, beside its finished function.
struct ArrowShape<'v, 'a> {
    parent: Option<u32>,
    source_span: Option<crate::bytecode::SourceSpan>,
    call_only: bool,
    value: &'v oxc_ast::ast::ArrowFunctionExpression<'a>,
    param_count: usize,
    parameter_atoms: Vec<Atom>,
    environment_atoms: Vec<Atom>,
    lexical_atoms: Vec<Atom>,
    strict: bool,
    kind: FunctionKind,
    super_home_atom: Option<Atom>,
    inherited_with_scope: bool,
    declared_parameters: Vec<u16>,
}

/// The kind of an arrow compiled in `context`: plain or `async`, and inside a class initializer or not.
fn arrow_kind(
    context: &super::replay::ArrowContext,
    value: &oxc_ast::ast::ArrowFunctionExpression<'_>,
) -> FunctionKind {
    FunctionKind::Arrow(Body::of(value.r#async, false), context.enclosure)
}

/// The record of a compiled arrow: its identity, its parameters, then its code and tables.
fn arrow_record(function: FunctionCompiler<'_, '_>, shape: ArrowShape<'_, '_>) -> BcFunction {
    let mut record = BcFunction {
        parent: shape.parent,
        kind: shape.kind,
        source_span: shape.source_span,
        params: shape.param_count as u16,
        length: shape
            .value
            .params
            .items
            .iter()
            .take_while(|item| item.initializer.is_none())
            .count() as u16,
        parameter_atoms: shape.parameter_atoms.into_iter().collect(),
        rest: shape.value.params.rest.is_some(),
        simple_parameters: !FunctionCompiler::has_non_simple_parameters(&shape.value.params),
        strict: shape.strict,
        super_home_atom: shape.super_home_atom,
        // A call-only arrow (`call_only`) closes as a `Value::known_closure`, with no function object.
        prototype_unobservable: shape.call_only,
        environment_atoms: shape.environment_atoms.into(),
        inherited_with_scope: shape.inherited_with_scope,
        lexical_atoms: shape.lexical_atoms.into(),
        dispatch: DispatchClass::General,
        ..Default::default()
    };
    record.rare = crate::bytecode::FunctionRare {
        declared_parameters: shape.declared_parameters.into(),
        ..Default::default()
    }
    .boxed();
    arrow_tables(&mut record, function);
    record
}

/// The tables of an arrow's record: its locals, bindings, handlers and code, as its finished
/// function holds them.
fn arrow_tables(record: &mut BcFunction, mut function: FunctionCompiler<'_, '_>) {
    record.name_bindings = function.name_bindings();
    record.undefined_register = function.used_undefined_register();
    record.environment_clones = function.per_site_environment_clones();
    record.locals = function.locals.len() as u16;
    record.local_atoms = function.locals.clone().into();
    record.local_registers = function.promoted_local_layout().into();
    record.binding_sites = std::mem::take(&mut function.records.binding_sites).into();
    record.source_positions = function.source_positions.freeze();
    record.registers = function.regs.max_reg;
    record.handlers = std::mem::take(&mut function.records.handlers).into();
    record.wide = function.wide;
    record.code = function.code;
    // As in `Compiler::compile_function`: no doubling slack beside the syntax tree.
    super::trim_slack(&mut record.code);
}

/// The function compiler of an arrow: its locals taken from `locals`, its scopes from its context
/// and its promoted locals from `plan`.
fn arrow_compiler<'a, 'b>(
    compiler: &'a mut Compiler<'b>,
    id: u32,
    value: &oxc_ast::ast::ArrowFunctionExpression<'_>,
    context: &super::replay::ArrowContext,
    locals: &mut ArrowLocals,
    promoted: &PromotedLocalPlan,
) -> FunctionCompiler<'a, 'b> {
    FunctionCompiler::new(
        compiler,
        FunctionFrame {
            locals: std::mem::take(&mut locals.locals),
            function_scope: std::mem::take(&mut locals.function_scope),
            annex_b_collisions: std::mem::take(&mut locals.annex_b_collisions),
            scopes: context.scopes.clone(),
            function_id: id,
            super_flags: (false, false),
            kind: arrow_kind(context, value),
            parameter_arguments_slot: None,
            parameter_local_count: locals.parameter_local_count,
            with_depth: context.with_depth,
            promoted_local_slots: &promoted.promoted_local_slots,
            clobbered_local_slots: &promoted.clobbered_local_slots,
        },
    )
}

/// Sets an arrow's function from its context before its body is emitted: its strictness, its
/// `super` and `this` bindings and its dynamic eval.
fn configure_arrow(
    function: &mut FunctionCompiler<'_, '_>,
    context: &super::replay::ArrowContext,
    locals: &ArrowLocals,
    source_span: Option<crate::bytecode::SourceSpan>,
    dynamic_eval: bool,
) {
    function
        .code
        .reserve(super::code_capacity_hint(source_span));
    function.strict = locals.strict;
    function.bookkeeping.declared_key = source_span.map(|span| span.start);
    function.supers.static_ = context.super_static;
    function.supers.home = context.super_home;
    function.supers.home_atom = context.super_home_atom;
    function.supers.call_binds_this = context.super_call_binds_this;
    function.this_override = context
        .lexical_this_atom
        .map(|atom| function.load_atom(atom));
    function.modes.dynamic_eval = dynamic_eval;
}

/// Declares an arrow's lexical slots, its parameters and its body lexical bindings, then emits
/// its body.
fn emit_arrow_contents(
    function: &mut FunctionCompiler<'_, '_>,
    value: &oxc_ast::ast::ArrowFunctionExpression<'_>,
    locals: &ArrowLocals,
) {
    let lexical_slots = locals
        .lexical_atoms
        .iter()
        .filter_map(|atom| function.regs.local_slots.get(atom).copied())
        .collect();
    function.initialize_tdz_slots(lexical_slots);
    function.emit_parameter_bindings(&value.params);
    function.push_body_lexical_bindings(&locals.body_lexicals);
    emit_arrow_body(function, &value.body);
}

/// The syntax, context and locals an arrow's record keeps beside its finished function.
fn arrow_shape<'v, 'a>(
    context: &super::replay::ArrowContext,
    value: &'v oxc_ast::ast::ArrowFunctionExpression<'a>,
    (source_span, call_only): (Option<crate::bytecode::SourceSpan>, bool),
    locals: ArrowLocals,
    declared_parameters: Vec<u16>,
) -> ArrowShape<'v, 'a> {
    ArrowShape {
        parent: context.parent,
        source_span,
        call_only,
        value,
        param_count: locals.param_count,
        parameter_atoms: locals.parameter_atoms,
        environment_atoms: locals.environment_atoms,
        lexical_atoms: locals.lexical_atoms,
        strict: locals.strict,
        kind: arrow_kind(context, value),
        super_home_atom: context.super_home_atom,
        inherited_with_scope: context.with_depth != 0,
        declared_parameters,
    }
}

/// The arrow's body as the early and promotion analyses read it: its statements, or its expression.
fn arrow_body_parts<'b, 'a>(
    body: &'b oxc_ast::ast::ArrowFunctionBody<'a>,
) -> (&'b [Statement<'a>], Option<&'b Expression<'a>>) {
    match body {
        oxc_ast::ast::ArrowFunctionBody::FunctionBody(body) => (&body.statements[..], None),
        body => (&[][..], body.as_expression()),
    }
}

/// Whether an arrow's block body opens with a `"use strict"` directive.
fn has_use_strict(body: &oxc_ast::ast::ArrowFunctionBody<'_>) -> bool {
    matches!(
        body,
        oxc_ast::ast::ArrowFunctionBody::FunctionBody(body)
            if body.directives.iter().any(|directive| directive.directive == "use strict")
    )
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
            function.emit(
                RETURN_OP,
                undefined,
                Register::from_raw(0),
                Register::from_raw(0),
                0,
            );
        }
        body => {
            let expression = body.as_expression().expect("arrow expression body");
            let result = function.expression(expression);
            function.emit(
                RETURN_OP,
                result,
                Register::from_raw(0),
                Register::from_raw(0),
                0,
            );
        }
    }
}
