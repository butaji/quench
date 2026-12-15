//! The phases of `Compiler::compile_function`: a function's binding layout, its prologue, its body
//! and the record that assembles them.
use super::*;
#[path = "function_assembly/emit.rs"]
mod emit;
#[path = "function_assembly/record.rs"]
mod record;
pub(super) use emit::{emit_function_body, emit_prologue, open_function};
pub(super) use record::function_record;

/// What `Compiler::compile_function` compiles: a function's syntax, its options and where it sits.
pub(super) struct FunctionSource<'f, 'b, 'o> {
    pub(super) name: Option<&'f str>,
    pub(super) body: &'b [Statement<'b>],
    pub(super) expression_body: Option<&'b Expression<'b>>,
    pub(super) parent: Option<u32>,
    pub(super) id: u32,
    pub(super) options: &'f FunctionOptions<'o>,
}

/// A body's own lexical bindings, the rest parameter its `arguments` aliases (`rest_alias`) and
/// whether it is strict, read before its locals.
struct BodyScope {
    lexicals: Vec<(Atom, LexicalBindingKind)>,
    atoms: Vec<Atom>,
    rest_alias: Option<String>,
    strict: bool,
}

/// The bindings of a function's own name: the binding of a named expression's name and its slot,
/// and the slots of its declared functions.
struct FunctionNameSlots {
    binding: Option<(Atom, Atom)>,
    self_binding_slot: Option<u16>,
    declared_functions: Vec<u16>,
}

/// `arguments` in a function: its atom, the slot holding the parameter scope's `arguments` object
/// when its formals need one, and the slot that materializes it (`arguments_binding_slot`).
struct ArgumentsLayout {
    atom: Atom,
    parameter_slot: Option<u16>,
    slot: Option<u16>,
}

/// How a function's formals bind: simply (`Function::simple_parameters`), directly, or apart with
/// just their hidden argument slots promotable.
struct ParameterForms {
    simple: bool,
    direct: bool,
    hidden: bool,
}

/// What a function's formals and body decide before it compiles: whether it evaluates or binds
/// names dynamically, how its parameters bind, what it promotes to registers and its parameters'
/// declared types.
pub(super) struct ParameterPlan {
    pub(super) direct_eval: early::DirectEvalFacts,
    simple_parameters: bool,
    promotion: PromotedLocalPlan,
    declared_parameters: Vec<u16>,
}

/// What `Compiler::compile_function` decides about a function before emitting it, read by its
/// prologue and its record.
pub(super) struct FunctionPlan {
    body: BodyScope,
    params: Vec<Atom>,
    names: FunctionNameSlots,
    capture_script_completion: bool,
    arguments: ArgumentsLayout,
    environment_atoms: crate::heap::ThinBoxSlice<Atom>,
    pub(super) parameters: ParameterPlan,
}

impl ParameterForms {
    fn of(options: &FunctionOptions<'_>) -> Self {
        let simple = !options.rest_override
            && options
                .defaults
                .is_none_or(|formal| !FunctionCompiler::has_non_simple_parameters(formal));
        let direct = !options.rest_override
            && options
                .defaults
                .is_none_or(FunctionCompiler::binds_parameters_directly);
        // A list binding its names apart through patterns or defaults that reach no parameter
        // scope promotes just its hidden argument slots; its bindings, which open dead zones,
        // stay plain locals for the later promotion that tracks them (`frame_registers`).
        let hidden = !direct
            && !options.rest_override
            && options
                .defaults
                .is_some_and(FunctionCompiler::arguments_promotable_apart);
        Self {
            simple,
            direct,
            hidden,
        }
    }
}

impl Compiler<'_> {
    /// Lays out the function's bindings and decides its parameters' forms and promotion; counts
    /// a dynamically binding function's scope for its children.
    pub(super) fn plan_function(
        &mut self,
        source: &FunctionSource<'_, '_, '_>,
        params: &[String],
        streamed: bool,
    ) -> (FunctionLocals, FunctionPlan) {
        let body = self.body_scope(source, streamed);
        let (params, mut layout) = self.function_locals(source, params, &body);
        let names = self.function_name_slots(source, &mut layout, params.len());
        let capture_script_completion =
            source.parent.is_none() && self.script.capture_script_completion;
        if capture_script_completion && !body.strict {
            retain_atoms(&mut layout.function_scope, |atom| {
                body.atoms.contains(&atom)
            });
        }
        let arguments = self.arguments_layout(source, &mut layout);
        let environment_atoms = layout
            .locals
            .iter()
            .copied()
            .filter(|atom| layout.function_scope.contains(*atom as usize))
            .collect();
        let parameters =
            self.parameter_plan(source, &params, &layout, &body, names.self_binding_slot);
        let plan = FunctionPlan {
            body,
            params,
            names,
            capture_script_completion,
            arguments,
            environment_atoms,
            parameters,
        };
        (layout, plan)
    }

    fn body_scope(&mut self, source: &FunctionSource<'_, '_, '_>, streamed: bool) -> BodyScope {
        let lexicals = self.collect_body_lexical_bindings(source.body);
        let atoms = lexicals.iter().map(|(atom, _)| *atom).collect();
        let rest_alias = rest_alias::rest_alias(
            source.options,
            (
                source.parent.is_none(),
                streamed,
                source.expression_body.is_some(),
            ),
            source.body,
        );
        BodyScope {
            lexicals,
            atoms,
            rest_alias,
            strict: self.root_strict || source.options.strictness.is_strict(),
        }
    }

    /// The function's parameter atoms (without a rest parameter its `arguments` aliases) and its
    /// locals: those parameters, then the other names its formals bind, each once.
    fn parameter_locals(
        &mut self,
        params: &[String],
        rest_aliased: bool,
        defaults: Option<&FormalParameters<'_>>,
    ) -> (Vec<Atom>, Vec<Atom>) {
        let params: Vec<Atom> = params[..params.len().saturating_sub(usize::from(rest_aliased))]
            .iter()
            .map(|name| self.atom(name))
            .collect();
        let mut locals = params.clone();
        if let Some(formal) = defaults {
            for name in FunctionCompiler::parameter_bound_names(formal) {
                let atom = self.atom(&name);
                if !locals.contains(&atom) {
                    locals.push(atom);
                }
            }
        }
        (params, locals)
    }

    fn function_locals(
        &mut self,
        source: &FunctionSource<'_, '_, '_>,
        params: &[String],
        body: &BodyScope,
    ) -> (Vec<Atom>, FunctionLocals) {
        let (params, mut locals) =
            self.parameter_locals(params, body.rest_alias.is_some(), source.options.defaults);
        let parameter_local_count = locals.len();
        let annex_b_collisions = self.annex_b_collisions(source.body);
        let mut function_scope = self.collect_locals(
            source.body,
            &mut locals,
            body.strict,
            source.parent.is_some(),
            &annex_b_collisions,
        );
        // A script's own top-level lexicals are the realm's global lexical bindings, which the root
        // and its nested functions reach by declaration index (`LoadGlobalLexical`,
        // `StoreGlobalLexical`). The root keeps no local slot or environment slot for them, so no
        // closure captures them. `root_lexical_atoms` is empty for a module and for an eval.
        if source.parent.is_none() && !self.root_lexical_atoms.is_empty() {
            locals.retain(|atom| !self.root_lexical_atoms.contains(atom));
            retain_atoms(&mut function_scope, |atom| {
                !self.root_lexical_atoms.contains(&atom)
            });
        }
        let layout = FunctionLocals {
            locals,
            function_scope,
            parameter_local_count,
            annex_b_collisions,
        };
        (params, layout)
    }

    fn function_name_slots(
        &mut self,
        source: &FunctionSource<'_, '_, '_>,
        layout: &mut FunctionLocals,
        param_count: usize,
    ) -> FunctionNameSlots {
        // Only a function-scope binding (a parameter, `var`, top-level declaration) shadows
        // the expression's own name; a block's or a catch clause's binding does not.
        let binding = self.self_name_binding(
            source.options.name_binding,
            &layout.function_scope,
            &mut layout.locals,
            source.id,
        );
        let self_binding_slot = binding.as_ref().and_then(|(_, binding)| {
            layout
                .locals
                .iter()
                .position(|atom| atom == binding)
                .and_then(|slot| u16::try_from(slot).ok())
        });
        let declared_functions = if source.parent.is_some() {
            self.declared_function_slots(source.body, &layout.locals, param_count)
        } else {
            Vec::new()
        };
        FunctionNameSlots {
            binding,
            self_binding_slot,
            declared_functions,
        }
    }

    fn arguments_layout(
        &mut self,
        source: &FunctionSource<'_, '_, '_>,
        layout: &mut FunctionLocals,
    ) -> ArgumentsLayout {
        let arguments = self.atom("arguments");
        let parameter_shadows_arguments =
            layout.locals[..layout.parameter_local_count].contains(&arguments);
        let has_arguments_binding = layout.locals.contains(&arguments);
        let parameter_slot = source
            .options
            .defaults
            .filter(|parameters| {
                has_arguments_binding
                    && !parameter_shadows_arguments
                    && !FunctionCompiler::binds_parameters_directly(parameters)
            })
            .map(|_| {
                let slot = layout.locals.len() as u16;
                layout
                    .locals
                    .push(self.atom("\0quench:parameter-arguments"));
                slot
            });
        let slot = arguments_binding_slot(
            layout,
            arguments,
            parameter_slot,
            source.parent.is_none() || source.options.kind.class_initializer(),
            parameter_shadows_arguments,
            has_arguments_binding,
        );
        ArgumentsLayout {
            atom: arguments,
            parameter_slot,
            slot,
        }
    }

    fn parameter_plan(
        &mut self,
        source: &FunctionSource<'_, '_, '_>,
        params: &[Atom],
        layout: &FunctionLocals,
        body: &BodyScope,
        self_binding_slot: Option<u16>,
    ) -> ParameterPlan {
        let options = source.options;
        let direct_eval =
            early::direct_eval_facts(options.defaults, source.body, source.expression_body);
        let forms = ParameterForms::of(options);
        let promote_plain_locals = promotes_plain_locals(
            source.parent,
            options,
            forms.direct,
            forms.hidden,
            direct_eval.eval,
        );
        let promotion = self.promoted_local_plan(
            promote_plain_locals,
            options.kind.is_async() || options.kind.is_generator(),
            forms.hidden.then_some(params.len()),
            Some((body.strict, params)),
            source.body,
            source.expression_body,
            &layout.locals,
            &layout.function_scope,
            &body.atoms,
            self_binding_slot,
        );
        self.names.dynamic_binding_scopes += u32::from(direct_eval.binds_dynamically());
        ParameterPlan {
            direct_eval,
            simple_parameters: forms.simple,
            promotion,
            declared_parameters: self.declared_parameter_types(options.defaults),
        }
    }

    /// The types a TypeScript checker declared for the formals' parameters.
    fn declared_parameter_types(&self, defaults: Option<&FormalParameters<'_>>) -> Vec<u16> {
        let names = self.formal_type_names();
        defaults.map_or_else(Vec::new, |formals| {
            typescript::declared_parameters(
                formals,
                self.checked_parameters.as_deref(),
                names.as_ref(),
            )
        })
    }
}
